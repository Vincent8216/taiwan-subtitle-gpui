//! Taiwan Subtitle 轉錄工具的 gpui-kit 版 GUI。
//!
//! 轉錄引擎仍是 `engine/transcribe.py`（MLX 只能從 Python 呼叫），
//! 這裡只負責介面：檢查／安裝套件、檢查／下載模型、選檔並轉錄，顯示進度與結果。

mod engine;

use futures::{StreamExt, channel::mpsc};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::{ActiveTheme, Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    AnyElement, AppContext as _, Bounds, Context, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    TaskExt as _, Window, WindowBounds, WindowOptions, div, px, size,
};

use engine::{Event, EventTx, Kind, Progress as Step, Row};

const LOG_LIMIT: usize = 500;
/// 引擎無法執行時在頂部橫幅顯示的解法。
const ENGINE_HELP: &str = "引擎無法執行。請雙擊「啟動.command」重新檢查環境；仍失敗請看下方「記錄」。";

/// 進度條的畫面狀態：`fraction` 為 None 時顯示不確定的滑動動畫。
#[derive(Clone, Debug, PartialEq)]
struct ProgressView {
    fraction: Option<f32>,
    label: String,
}

/// 「環境」區一個檢查項目（系統套件或 AI 模型）的狀態。
#[derive(Clone, Debug, PartialEq)]
enum Status {
    /// 啟動後還沒有結果。
    Checking,
    /// 引擎本身無法執行，沒有任何逐項結果。
    EngineFailed,
    /// 引擎回報的逐項結果（至少一項）。
    Rows(Vec<Row>),
}

impl Status {
    /// 由引擎輸出建立狀態；沒有任何結果時視為引擎無法執行。
    fn from_output(stdout: &str) -> Self {
        let rows = engine::parse_status(stdout);
        if rows.is_empty() { Status::EngineFailed } else { Status::Rows(rows) }
    }

    fn ready(&self) -> bool {
        matches!(self, Status::Rows(rows) if all_ok(rows))
    }

    /// 逐項結果；其他狀態沒有可列出的項目。
    fn rows(&self) -> &[Row] {
        match self {
            Status::Rows(rows) => rows,
            _ => &[],
        }
    }
}

pub struct App {
    engine: std::path::PathBuf,
    deps: Status,
    models: Status,
    model_dir: Option<String>,
    log: Vec<SharedString>,
    busy: bool,
    progress: Option<ProgressView>,
    result: Option<String>,
    // 頂部橫幅：目前最需要使用者處理的問題（原因＋解法）。
    problem: Option<String>,
    open_folder_after: bool,
    // 收折狀態：預設只露出需要注意的資訊。
    deps_open: bool,
    models_open: bool,
    log_open: bool,
    tx: EventTx,
    _poll: Task<()>,
}

impl App {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (tx, mut rx) = mpsc::unbounded::<Event>();
        // 子行程的輸出經 channel 送回；沒有事件時不喚醒，同一批到達的事件合併成一次更新。
        let poll = cx.spawn(async move |this, cx| {
            while let Some(first) = rx.next().await {
                let mut events = vec![first];
                while let Ok(event) = rx.try_recv() {
                    events.push(event);
                }
                if this.update(cx, |app, cx| app.apply(events, cx)).is_err() {
                    break; // 視窗已關閉
                }
            }
        });

        let engine = engine::engine_dir();
        let mut log = vec![SharedString::from(format!("引擎目錄：{}", engine.display()))];
        let problem = engine::check_engine(&engine);
        if let Some(text) = &problem {
            log.push(text.clone().into());
        }
        let mut app = Self {
            log,
            problem,
            engine,
            deps: Status::Checking,
            models: Status::Checking,
            model_dir: None,
            busy: false,
            progress: None,
            result: None,
            open_folder_after: true,
            deps_open: false,
            models_open: false,
            log_open: false,
            tx,
            _poll: poll,
        };
        app.refresh_status();
        app
    }

    fn refresh_status(&mut self) {
        engine::run(&self.engine, Kind::Deps, &["--check-deps"], self.tx.clone());
        engine::run(&self.engine, Kind::Models, &["--check-models"], self.tx.clone());
    }

    fn push_log(&mut self, line: String) {
        push_bounded(&mut self.log, line.into(), LOG_LIMIT);
    }

    fn start_task(&mut self, kind: Kind, args: &[&str]) {
        if self.busy {
            return;
        }
        self.busy = true;
        engine::run(&self.engine, kind, args, self.tx.clone());
    }

    fn start_install(&mut self) {
        self.push_log("\n開始安裝缺少的套件…".into());
        self.start_task(Kind::Install, &["--install-deps"]);
    }

    fn start_download(&mut self) {
        self.push_log("\n開始下載 / 更新模型…".into());
        self.start_task(Kind::Download, &["--download-models"]);
    }

    fn start_pick_and_transcribe(&mut self) {
        if self.busy {
            return;
        }
        // 選檔對話框會阻塞，放到背景執行緒；結果以 Event::Picked 回來。
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.unbounded_send(Event::Picked(engine::pick_media()));
        });
    }

    fn start_pick_model_dir(&mut self) {
        if self.busy {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.unbounded_send(Event::PickedFolder(engine::pick_folder()));
        });
    }

    /// 引擎能找到檔案卻無法執行時，在頂部橫幅說明（不覆蓋更具體的問題）。
    fn note_engine_failure(&mut self) {
        if self.deps == Status::EngineFailed || self.models == Status::EngineFailed {
            self.problem.get_or_insert_with(|| ENGINE_HELP.into());
        }
    }

    /// 任務結束：成功寫一行訊息，失敗寫記錄並在頂部給出原因與解法。
    fn finish_task(&mut self, kind: Kind, ok: bool, success_text: &str) {
        if ok {
            self.push_log(success_text.into());
            self.problem = None;
        } else {
            self.push_log("失敗，請看下方記錄的錯誤訊息。".into());
            self.problem = Some(failure_message(kind).into());
        }
    }

    fn apply(&mut self, events: Vec<Event>, cx: &mut Context<Self>) {
        for event in events {
            match event {
                Event::Line(line) => {
                    if let Some(step) = engine::parse_progress(&line) {
                        self.progress = Some(progress_view(step));
                    }
                    self.push_log(line);
                }
                Event::PickedFolder(None) | Event::Picked(None) => {}
                // 選檔對話框開著時別的工作可能已經開始；不能假裝轉錄已啟動。
                Event::PickedFolder(Some(_)) | Event::Picked(Some(_)) if self.busy => {
                    self.push_log("有其他工作進行中，完成後再試一次。".into());
                }
                Event::PickedFolder(Some(path)) => {
                    self.push_log(format!("\n--- 更改模型存放位置：{path} ---"));
                    let args = engine::set_model_dir_args(&path);
                    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                    self.start_task(Kind::SetModelDir, &refs);
                }
                Event::Picked(Some(path)) => {
                    self.push_log(format!("\n--- 開始轉錄：{path} ---"));
                    self.result = None;
                    self.problem = None;
                    self.progress = Some(ProgressView {
                        fraction: None,
                        label: "準備音訊…".into(),
                    });
                    self.start_task(Kind::Transcribe, &[path.as_str(), "--verbose"]);
                }
                Event::Done { kind, ok, stdout } => match kind {
                    Kind::Deps => {
                        self.deps = Status::from_output(&stdout);
                        self.note_engine_failure();
                    }
                    Kind::Models => {
                        self.models = Status::from_output(&stdout);
                        self.model_dir = engine::parse_model_dir(&stdout);
                        self.note_engine_failure();
                    }
                    Kind::SetModelDir => {
                        self.busy = false;
                        self.finish_task(kind, ok, "模型存放位置已更新。");
                        // 失敗時 stdout 是空的；直接解析會把模型狀態洗成「無法檢查」，改為重新檢查。
                        self.refresh_status();
                    }
                    Kind::Install | Kind::Download => {
                        self.busy = false;
                        self.finish_task(kind, ok, "完成。");
                        self.refresh_status();
                    }
                    Kind::Transcribe => {
                        self.busy = false;
                        self.progress = None;
                        match stdout.lines().find_map(|l| l.strip_prefix("SRT: ")) {
                            Some(srt) if ok => {
                                self.push_log(format!("字幕已儲存：{srt}"));
                                if self.open_folder_after {
                                    engine::open_containing_folder(srt);
                                }
                                self.result = Some(srt.to_string());
                                self.problem = None;
                            }
                            _ => self.finish_task(kind, false, ""),
                        }
                    }
                },
            }
        }
        cx.notify();
    }
}

/// 至少有一項且全部通過才算就緒。
fn all_ok(rows: &[Row]) -> bool {
    !rows.is_empty() && rows.iter().all(|r| r.ok)
}

/// 追加一項；超過上限時從最舊的開始丟掉。
fn push_bounded<T>(log: &mut Vec<T>, item: T, limit: usize) {
    log.push(item);
    if log.len() > limit {
        let excess = log.len() - limit;
        log.drain(..excess);
    }
}

/// 各任務失敗時最常見的原因與解法，顯示在頂部橫幅。
fn failure_message(kind: Kind) -> &'static str {
    match kind {
        Kind::Install => "套件安裝失敗。請確認網路連線後，再按一次「安裝套件」。詳細錯誤請看下方「記錄」。",
        Kind::Download => "模型下載失敗。請確認網路與磁碟空間（約需 2.4 GB）後，再按一次「下載模型」。詳細錯誤請看下方「記錄」。",
        Kind::SetModelDir => "無法更改模型位置。若目標資料夾已有模型，請改選空資料夾。詳細錯誤請看下方「記錄」。",
        Kind::Transcribe => "轉錄失敗。常見原因：ffmpeg 未安裝（請在終端機執行 brew install ffmpeg）、檔案損毀或格式不支援。詳細錯誤請看下方「記錄」。",
        Kind::Deps | Kind::Models => "檢查失敗。詳細錯誤請看下方「記錄」。",
    }
}

/// 模型存放位置的文字：已知路徑 → 路徑；還在檢查 → 檢查中；引擎無法執行 → 無法取得。
fn location_label(model_dir: Option<&str>, models: &Status) -> String {
    match (model_dir, models) {
        (Some(dir), _) => dir.to_string(),
        (None, Status::Checking) => "檢查中…".into(),
        (None, _) => "無法取得".into(),
    }
}

/// 把引擎的進度事件轉成進度條狀態。
fn progress_view(step: Step) -> ProgressView {
    match step {
        Step::Loading => ProgressView {
            fraction: None,
            label: "載入辨識模型…".into(),
        },
        Step::Chunk { current, total } => ProgressView {
            fraction: Some((current - 1) as f32 / total as f32),
            label: format!("辨識第 {current} / {total} 段"),
        },
        // 最後一段送進辨識後，剩下的是對齊時間軸與寫檔，進度無法量化。
        Step::LastChunk => ProgressView {
            fraction: None,
            label: "辨識最後一段，接著對齊時間軸…".into(),
        },
    }
}

/// 摘要列的語氣：決定圖示與顏色。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tone {
    Muted,
    Good,
    Bad,
}

/// 「環境」區一個項目的摘要：圖示、語氣與文字。
fn section_state(status: &Status) -> (IconName, Tone, String) {
    match status {
        Status::Checking => (IconName::LoaderCircle, Tone::Muted, "檢查中…".into()),
        Status::EngineFailed => (IconName::CircleX, Tone::Bad, "無法檢查，請看上方提示".into()),
        Status::Rows(rows) => {
            let ok = rows.iter().filter(|r| r.ok).count();
            if all_ok(rows) {
                (IconName::CircleCheck, Tone::Good, format!("全部就緒（{ok}/{}）", rows.len()))
            } else {
                (IconName::CircleX, Tone::Bad, format!("缺少 {} 項", rows.len() - ok))
            }
        }
    }
}

fn tone_color(tone: Tone, cx: &Context<App>) -> Hsla {
    match tone {
        Tone::Muted => cx.theme().muted_foreground,
        Tone::Good => cx.theme().primary,
        Tone::Bad => cx.theme().danger,
    }
}

/// 單列狀態：圖示（形狀區分，不只靠顏色）、名稱、靠右的次要資訊；缺少時下方附上解法。
fn status_row(row: &Row, cx: &Context<App>) -> impl IntoElement {
    let (name, detail) = row.text.split_once(": ").unwrap_or((row.text.as_str(), ""));
    let (icon, tone) = if row.ok { (IconName::CircleCheck, Tone::Good) } else { (IconName::CircleX, Tone::Bad) };
    let line = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(Icon::new(icon).small().text_color(tone_color(tone, cx)))
        .child(div().flex_1().min_w_0().text_sm().child(name.to_string()))
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(detail.to_string()),
        );
    div()
        .flex()
        .flex_col()
        .py_1()
        .child(line)
        .children(row.hint.clone().map(|hint| {
            div()
                .pl_6()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(format!("解法：{hint}"))
        }))
}

/// 一個收折區塊的摘要列：左邊是結論，右邊是動作與展開鈕。
fn summary_row(
    icon: IconName,
    color: Hsla,
    title: &'static str,
    detail: String,
    actions: impl IntoElement,
    cx: &Context<App>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(Icon::new(icon).small().text_color(color))
        .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(detail),
        )
        .child(actions)
}

/// 「環境」區一個項目的摘要列（系統套件、AI 模型共用）。
fn section_summary(title: &'static str, status: &Status, actions: impl IntoElement, cx: &Context<App>) -> AnyElement {
    let (icon, tone, detail) = section_state(status);
    summary_row(icon, tone_color(tone, cx), title, detail, actions, cx).into_any_element()
}

/// 展開／收起詳情的按鈕；`flag` 指向 App 裡對應的展開狀態。
fn details_toggle(cx: &Context<App>, id: &'static str, open: bool, flag: fn(&mut App) -> &mut bool) -> impl IntoElement {
    Button::new(id)
        .small()
        .ghost()
        .label(if open { "隱藏詳情" } else { "顯示詳情" })
        .on_click(cx.listener(move |this, _, _, cx| {
            let open = flag(this);
            *open = !*open;
            cx.notify();
        }))
}

impl Render for App {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let deps_ready = self.deps.ready();
        let models_ready = self.models.ready();
        let can_transcribe = deps_ready && models_ready && !self.busy;
        let busy = self.busy;

        // ── 主要區：先看到的是主任務 ──
        // 主要動作說明為什麼不能按，而不是只把按鈕變灰。
        let hint = if busy {
            "轉錄進行中，完成前無法再次開始。"
        } else if !deps_ready {
            "請先安裝缺少的系統套件（見下方「環境」）。"
        } else if !models_ready {
            "請先下載 AI 語音模型（見下方「環境」）。"
        } else {
            "字幕會存在影音檔所在的資料夾。"
        };

        let progress = self.progress.clone().map(|view| {
            let mut bar = Progress::new("transcribe-progress").loading(view.fraction.is_none());
            if let Some(fraction) = view.fraction {
                bar = bar.value(fraction * 100.0);
            }
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(bar)
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(view.label),
                )
        });

        let result = self.result.clone().map(|srt| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(Icon::new(IconName::CircleCheck).small().text_color(cx.theme().primary))
                .child(div().flex_1().min_w_0().text_sm().child(format!("字幕已儲存：{srt}")))
        });

        let problem_block = self.problem.clone().map(|text| {
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap_2()
                .p_3()
                .rounded_md()
                .bg(cx.theme().secondary)
                .child(Icon::new(IconName::CircleX).small().text_color(cx.theme().danger))
                .child(div().flex_1().min_w_0().text_sm().child(text))
        });

        let main_block = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(cx.theme().secondary)
            .children(problem_block)
            .child(
                Button::new("transcribe")
                    .primary()
                    .large()
                    .w_full()
                    .label("選擇影音檔並開始轉錄…")
                    .disabled(!can_transcribe)
                    .on_click(cx.listener(|this, _, _, _| this.start_pick_and_transcribe())),
            )
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(hint))
            .child(
                Checkbox::new("open-folder")
                    .label("轉換結束後開啟輸出資料夾")
                    .checked(self.open_folder_after)
                    .on_change(cx.listener(|this, value, _, cx| {
                        this.open_folder_after = *value;
                        cx.notify();
                    })),
            )
            .children(progress)
            .children(result);

        // ── 環境：預設只給結論，缺東西才露出安裝或下載 ──
        let deps_actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .children((!deps_ready && matches!(self.deps, Status::Rows(_))).then(|| {
                Button::new("install")
                    .small()
                    .outline()
                    .label("安裝套件")
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, _| this.start_install()))
            }))
            .child(details_toggle(cx, "deps-toggle", self.deps_open, |app| &mut app.deps_open));
        let deps_summary = section_summary("系統套件", &self.deps, deps_actions, cx);

        let models_actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                Button::new("model-dir")
                    .small()
                    .outline()
                    .label("更改位置…")
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, _| this.start_pick_model_dir())),
            )
            .children((!models_ready && matches!(self.models, Status::Rows(_))).then(|| {
                Button::new("download")
                    .small()
                    .outline()
                    .label("下載模型")
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, _| this.start_download()))
            }))
            .child(details_toggle(cx, "models-toggle", self.models_open, |app| &mut app.models_open));
        let models_summary = section_summary("AI 語音模型", &self.models, models_actions, cx);

        // 詳情只在展開時出現；縮排表示它從屬於上方那一列。
        let deps_details = self.deps_open.then(|| {
            div()
                .flex()
                .flex_col()
                .pl_6()
                .children(self.deps.rows().iter().map(|row| status_row(row, cx)))
        });
        let models_details = self.models_open.then(|| {
            div()
                .flex()
                .flex_col()
                .pl_6()
                .children(self.models.rows().iter().map(|row| status_row(row, cx)))
        });

        // 模型存放位置常駐顯示，方便確認下載會存到哪裡。
        let models_location = div()
            .pl_6()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(format!("存放位置：{}", location_label(self.model_dir.as_deref(), &self.models)));

        let environment = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child("環境"))
            .child(deps_summary)
            .children(deps_details)
            .child(models_summary)
            .child(models_location)
            .children(models_details);

        // ── 記錄：預設收起 ──
        let log_header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(div().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child("記錄"))
            .child(
                Button::new("log-toggle")
                    .small()
                    .ghost()
                    .label(if self.log_open { "隱藏記錄" } else { "顯示記錄" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.log_open = !this.log_open;
                        cx.notify();
                    })),
            );
        let log_body = self.log_open.then(|| {
            div()
                .id("log")
                .h_56()
                .overflow_y_scroll()
                .p_2()
                .rounded_md()
                .bg(cx.theme().secondary)
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .children(self.log.iter().map(|line| div().child(line.clone())))
        });

        // 視窗高度有限：內容超出時整體可捲動，「環境」與「記錄」不會被裁掉。
        div()
            .id("root")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .gap_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xl().font_weight(gpui_kit::FontWeight::BOLD).child("字幕轉錄"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("廣東話、台語、華語語音轉繁體中文字幕，在本機 Apple Silicon 上執行"),
                    ),
            )
            .child(main_block)
            .child(environment)
            .child(div().flex().flex_col().gap_2().child(log_header).children(log_body))
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx); // 必須最先呼叫
            Theme::change(ThemeMode::Dark, None, cx);
            // 小工具式的視窗：寬約 560、高約 520，置中開啟。
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(560.0), px(520.0)),
                    cx,
                ))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |_, cx| cx.new(App::new)).detach_and_log_err(cx);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ok: bool) -> Row {
        Row { ok, text: String::new(), hint: None }
    }

    #[test]
    fn all_ok_requires_nonempty_and_every_row_ok() {
        assert!(!all_ok(&[]));
        assert!(all_ok(&[row(true), row(true)]));
        assert!(!all_ok(&[row(true), row(false)]));
    }

    #[test]
    fn push_bounded_drops_oldest_lines() {
        let mut log = Vec::new();
        for i in 0..5 {
            push_bounded(&mut log, format!("line {i}"), 3);
        }
        assert_eq!(log, vec!["line 2", "line 3", "line 4"]);
    }

    #[test]
    fn progress_view_maps_chunks_to_fraction() {
        let mid = progress_view(Step::Chunk { current: 2, total: 4 });
        assert_eq!(mid.fraction, Some(0.25));
        assert_eq!(mid.label, "辨識第 2 / 4 段");

        assert_eq!(progress_view(Step::Loading).fraction, None);
        assert_eq!(progress_view(Step::LastChunk).fraction, None);
    }

    #[test]
    fn empty_engine_output_is_engine_failure_not_checking_forever() {
        assert_eq!(Status::from_output(""), Status::EngineFailed);
        assert!(matches!(Status::from_output("[OK] a: b\n"), Status::Rows(_)));
        assert!(!Status::Checking.ready());
        assert!(!Status::EngineFailed.ready());
    }

    #[test]
    fn section_state_describes_each_status() {
        assert_eq!(section_state(&Status::Checking).1, Tone::Muted);
        assert_eq!(section_state(&Status::EngineFailed).1, Tone::Bad);
        let (_, tone, detail) = section_state(&Status::Rows(vec![row(true), row(true)]));
        assert_eq!((tone, detail.as_str()), (Tone::Good, "全部就緒（2/2）"));
        let (_, tone, detail) = section_state(&Status::Rows(vec![row(true), row(false)]));
        assert_eq!((tone, detail.as_str()), (Tone::Bad, "缺少 1 項"));
    }

    #[test]
    fn location_never_stays_on_checking_after_engine_failure() {
        assert_eq!(location_label(None, &Status::Checking), "檢查中…");
        assert_eq!(location_label(None, &Status::EngineFailed), "無法取得");
        assert_eq!(location_label(Some("/x"), &Status::EngineFailed), "/x");
    }
}
