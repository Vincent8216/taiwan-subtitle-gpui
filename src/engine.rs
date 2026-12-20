//! 呼叫既有的 Python 轉錄引擎（transcribe.py）。子行程的輸出以 channel 回傳給 UI。

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Deps,
    Models,
    Install,
    Download,
    Transcribe,
}

pub enum Event {
    Line(String),
    Picked(Option<String>),
    Done {
        kind: Kind,
        ok: bool,
        stdout: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub ok: bool,
    pub text: String,
}

/// 引擎目錄順序：環境變數 `TAIWAN_SUBTITLE_ENGINE` → 打包版（App Support）→ 專案內 `engine/`。
pub fn engine_dir() -> PathBuf {
    resolve_engine_dir(
        std::env::var_os("TAIWAN_SUBTITLE_ENGINE"),
        is_bundled(),
        // 編譯時期的路徑：`cargo run` 時指向本專案所在的位置。
        Path::new(env!("CARGO_MANIFEST_DIR")),
        std::env::var_os("HOME").map(PathBuf::from),
    )
}

fn resolve_engine_dir(
    env_override: Option<OsString>,
    bundled: bool,
    project: &Path,
    home: Option<PathBuf>,
) -> PathBuf {
    if let Some(dir) = env_override {
        return PathBuf::from(dir);
    }
    if bundled {
        // 打包版的 .app 唯讀且會被替換，可寫入的引擎與模型放在使用者資料夾。
        // 用獨立的資料夾名稱，不與 GUI 版（TaiwanSubtitle）的設定與模型混在一起。
        let home = home.unwrap_or_else(|| PathBuf::from("."));
        return home.join("Library/Application Support/TaiwanSubtitle-gpui/engine");
    }
    project.join("engine")
}

/// 是否從 .app 套件內執行（`…/X.app/Contents/MacOS/<執行檔>`）。
pub fn is_bundled() -> bool {
    bundled_engine_source().is_some()
}

/// .app 內隨附的引擎檔目錄（`Contents/Resources/engine`）。
fn bundled_engine_source() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let contents = exe.parent()?.parent()?;
    let is_app = contents.parent()?.extension().is_some_and(|ext| ext == "app");
    let src = contents.join("Resources/engine");
    (is_app && src.is_dir()).then_some(src)
}

/// 打包版啟動時準備可寫入的引擎目錄：同步引擎檔、必要時建立 `.venv`。回傳要顯示在記錄區的訊息。
pub fn prepare_bundled_engine(engine: &Path) -> Vec<String> {
    let Some(src) = bundled_engine_source() else {
        return Vec::new();
    };
    let mut messages = Vec::new();
    if let Err(err) = sync_engine_files(&src, engine) {
        messages.push(format!("無法同步引擎檔到 {}：{err}", engine.display()));
        return messages;
    }
    if engine.join(".venv/bin/python").is_file() {
        return messages;
    }
    match find_system_python() {
        Some(python) => {
            let status = Command::new(&python).args(["-m", "venv"]).arg(engine.join(".venv")).status();
            match status {
                Ok(s) if s.success() => messages.push(format!("已建立虛擬環境（{}）。", python.display())),
                _ => messages.push(format!("建立虛擬環境失敗（使用 {}）。", python.display())),
            }
        }
        None => messages.push(
            "找不到 Python 3.13。請先執行 brew install python@3.13，再重新開啟本程式。".into(),
        ),
    }
    messages
}

/// 把 `src` 的引擎檔複製到 `dst`；內容相同的檔案不覆蓋。
pub fn sync_engine_files(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for name in ["transcribe.py", "requirements.lock"] {
        let from = std::fs::read(src.join(name))?;
        if std::fs::read(dst.join(name)).ok().as_deref() != Some(from.as_slice()) {
            std::fs::write(dst.join(name), from)?;
        }
    }
    Ok(())
}

/// 系統上的 Python 3.13（Homebrew 的 Apple Silicon / Intel 路徑）。
fn find_system_python() -> Option<PathBuf> {
    ["/opt/homebrew/bin/python3.13", "/usr/local/bin/python3.13"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

/// 引擎目錄缺少必要檔案時，回傳要顯示給使用者的說明；正常時回傳 None。
pub fn check_engine(engine: &Path) -> Option<String> {
    let mut missing = Vec::new();
    if !engine.join("transcribe.py").is_file() {
        missing.push("transcribe.py");
    }
    if !engine.join(".venv/bin/python").is_file() {
        missing.push(".venv/bin/python");
    }
    (!missing.is_empty()).then(|| {
        format!(
            "找不到引擎檔案（{}）：{}。請依 README 建立 engine/.venv，或設定環境變數 TAIWAN_SUBTITLE_ENGINE。",
            engine.display(),
            missing.join("、")
        )
    })
}

/// 解析 `--check-deps` / `--check-models` 的輸出，只取 `[OK]` / `[MISSING]` 行。
pub fn parse_status(stdout: &str) -> Vec<Row> {
    stdout
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("[OK] ") {
                Some(Row { ok: true, text: rest.to_string() })
            } else {
                line.strip_prefix("[MISSING] ")
                    .map(|rest| Row { ok: false, text: rest.to_string() })
            }
        })
        .collect()
}

/// 引擎 `--verbose` 轉錄時輸出的進度事件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// `[ASR] 載入 …`：正在載入辨識模型。
    Loading,
    /// `[ASR] chunk i/n …`：正在辨識第 i 段（從 1 起算）。
    Chunk { current: usize, total: usize },
    /// 最後一段已送進辨識，之後是對齊與寫檔。
    LastChunk,
}

/// 解析單行引擎輸出；不是進度行時回傳 None。
pub fn parse_progress(line: &str) -> Option<Progress> {
    let rest = line.trim().strip_prefix("[ASR] ")?;
    if rest.starts_with("載入") {
        return Some(Progress::Loading);
    }
    let fraction = rest.strip_prefix("chunk ")?.split_whitespace().next()?;
    let (current, total) = fraction.split_once('/')?;
    let current: usize = current.parse().ok()?;
    let total: usize = total.parse().ok()?;
    if current == 0 || total == 0 || current > total {
        return None;
    }
    Some(if current == total {
        Progress::LastChunk
    } else {
        Progress::Chunk { current, total }
    })
}

/// 引擎回報的模型存放目錄（`--check-models` 第一行）。
pub fn parse_model_dir(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix("模型存放目錄："))
        .map(|s| s.trim().to_string())
}

/// 在背景執行緒啟動引擎；輸出逐行送進 `tx`，結束時送出 `Event::Done`。
pub fn run(engine: &Path, kind: Kind, args: &[&str], tx: Sender<Event>) {
    let python = engine.join(".venv/bin/python");
    let script = engine.join("transcribe.py");
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let engine = engine.to_path_buf();
    // 狀態檢查很安靜，不需要逐行回報到 log。
    let echo = !matches!(kind, Kind::Deps | Kind::Models);

    std::thread::spawn(move || {
        let spawned = Command::new(&python)
            .arg(&script)
            .args(&args)
            .current_dir(&engine)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(err) => {
                let _ = tx.send(Event::Line(format!("無法啟動引擎 {}：{err}", python.display())));
                let _ = tx.send(Event::Done { kind, ok: false, stdout: String::new() });
                return;
            }
        };

        let stderr = child.stderr.take();
        let tx_err = tx.clone();
        let stderr_thread = std::thread::spawn(move || {
            if let Some(stderr) = stderr {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if echo {
                        let _ = tx_err.send(Event::Line(line));
                    }
                }
            }
        });

        let mut collected = String::new();
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                collected.push_str(&line);
                collected.push('\n');
                if echo {
                    let _ = tx.send(Event::Line(line));
                }
            }
        }
        let _ = stderr_thread.join();
        let ok = child.wait().map(|status| status.success()).unwrap_or(false);
        let _ = tx.send(Event::Done { kind, ok, stdout: collected });
    });
}

/// 在 Finder 開啟檔案所在的資料夾（`open <資料夾>`）；失敗時不影響轉錄結果。
pub fn open_containing_folder(file: &str) {
    if let Some(dir) = Path::new(file).parent() {
        let _ = Command::new("open").arg(dir).spawn();
    }
}

/// 用 AppleScript 開啟原生選檔對話框；取消時回傳 None。
pub fn pick_media() -> Option<String> {
    let output = Command::new("osascript")
        .args(["-e", "POSIX path of (choose file)"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!path.is_empty()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ok_and_missing_rows_and_skips_hints() {
        let out = "[OK] Apple MLX 運算框架: 已安裝（v0.32.2）\n\
                   [MISSING] 音訊/影片轉檔工具 (ffmpeg): 尚未安裝\n\
                   \u{0020}      -> brew install ffmpeg\n\
                   模型存放目錄：/tmp/x\n";
        let rows = parse_status(out);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].ok);
        assert_eq!(rows[0].text, "Apple MLX 運算框架: 已安裝（v0.32.2）");
        assert!(!rows[1].ok);
        assert_eq!(rows[1].text, "音訊/影片轉檔工具 (ffmpeg): 尚未安裝");
    }

    #[test]
    fn parses_progress_lines() {
        assert_eq!(parse_progress("[ASR] 載入 Alkd/TEA-ASR"), Some(Progress::Loading));
        assert_eq!(
            parse_progress("[ASR] chunk 2/5 00:04:00,000"),
            Some(Progress::Chunk { current: 2, total: 5 })
        );
        assert_eq!(parse_progress("[ASR] chunk 5/5 00:16:00,000"), Some(Progress::LastChunk));
        assert_eq!(parse_progress("[ASR] chunk 0/5 x"), None);
        assert_eq!(parse_progress("[ASR] chunk 6/5 x"), None);
        assert_eq!(parse_progress("[done] ASR=x"), None);
        assert_eq!(parse_progress("SRT: /tmp/a.srt"), None);
    }

    #[test]
    fn engine_dir_order_env_then_bundle_then_project() {
        let project = Path::new("/work/gpui");
        let home = Some(PathBuf::from("/Users/x"));
        assert_eq!(
            resolve_engine_dir(Some("/custom".into()), true, project, home.clone()),
            PathBuf::from("/custom")
        );
        assert_eq!(
            resolve_engine_dir(None, true, project, home),
            PathBuf::from("/Users/x/Library/Application Support/TaiwanSubtitle-gpui/engine")
        );
        assert_eq!(resolve_engine_dir(None, false, project, None), PathBuf::from("/work/gpui/engine"));
    }

    #[test]
    fn sync_copies_changed_files_only() {
        let base = std::env::temp_dir().join(format!("gpui-sync-test-{}", std::process::id()));
        let (src, dst) = (base.join("src"), base.join("dst"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("transcribe.py"), "v1").unwrap();
        std::fs::write(src.join("requirements.lock"), "pkg==1").unwrap();

        sync_engine_files(&src, &dst).unwrap();
        assert_eq!(std::fs::read_to_string(dst.join("transcribe.py")).unwrap(), "v1");

        std::fs::write(src.join("transcribe.py"), "v2").unwrap();
        sync_engine_files(&src, &dst).unwrap();
        assert_eq!(std::fs::read_to_string(dst.join("transcribe.py")).unwrap(), "v2");
        assert_eq!(std::fs::read_to_string(dst.join("requirements.lock")).unwrap(), "pkg==1");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn check_engine_reports_missing_files() {
        let msg = check_engine(Path::new("/definitely/not/here")).expect("should report");
        assert!(msg.contains("transcribe.py"));
        assert!(msg.contains(".venv/bin/python"));
        assert!(msg.contains("TAIWAN_SUBTITLE_ENGINE"));
    }

    #[test]
    fn parses_model_dir_line() {
        let out = "模型存放目錄：/Users/x/models/huggingface\n[OK] a: b\n";
        assert_eq!(parse_model_dir(out).as_deref(), Some("/Users/x/models/huggingface"));
        assert_eq!(parse_model_dir("[OK] a: b\n"), None);
    }
}
