//! 呼叫既有的 Python 轉錄引擎（transcribe.py）。子行程的輸出以 channel 回傳給 UI。

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use futures::channel::mpsc::UnboundedSender;

/// 子行程與背景執行緒送回 UI 的事件通道（無界、同步送出，UI 端有事件才喚醒）。
pub type EventTx = UnboundedSender<Event>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Deps,
    Models,
    Install,
    Download,
    SetModelDir,
    Transcribe,
}

pub enum Event {
    Line(String),
    Picked(Option<String>),
    PickedFolder(Option<String>),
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
    /// 缺少時引擎給的解法，例如 `brew install ffmpeg`。
    pub hint: Option<String>,
}

/// 引擎目錄：環境變數 `TAIWAN_SUBTITLE_ENGINE` 優先，否則是本專案內的 `engine/`。
pub fn engine_dir() -> PathBuf {
    // 編譯時期的路徑：`cargo run` 時指向本專案所在的位置。
    engine_dir_from(std::env::var_os("TAIWAN_SUBTITLE_ENGINE"), Path::new(env!("CARGO_MANIFEST_DIR")))
}

fn engine_dir_from(env_override: Option<OsString>, project: &Path) -> PathBuf {
    env_override.map(PathBuf::from).unwrap_or_else(|| project.join("engine"))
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
            "找不到引擎檔案（{}）：{}。請關閉本視窗，改雙擊「啟動.command」，它會自動建立環境（說明見 README）。",
            engine.display(),
            missing.join("、")
        )
    })
}

/// 解析 `--check-deps` / `--check-models` 的輸出：`[OK]` / `[MISSING]` 行，以及緊接在 MISSING 後面的 `->` 解法。
pub fn parse_status(stdout: &str) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("[OK] ") {
            rows.push(Row { ok: true, text: rest.to_string(), hint: None });
        } else if let Some(rest) = line.strip_prefix("[MISSING] ") {
            rows.push(Row { ok: false, text: rest.to_string(), hint: None });
        } else if let (Some(hint), Some(row)) =
            (line.strip_prefix("->"), rows.last_mut().filter(|r| !r.ok))
        {
            row.hint = Some(hint.trim().to_string());
        }
    }
    rows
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
pub fn run(engine: &Path, kind: Kind, args: &[&str], tx: EventTx) {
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
                let _ = tx.unbounded_send(Event::Line(format!("無法啟動引擎 {}：{err}", python.display())));
                let _ = tx.unbounded_send(Event::Done { kind, ok: false, stdout: String::new() });
                return;
            }
        };

        let stderr = child.stderr.take();
        let tx_err = tx.clone();
        let stderr_thread = std::thread::spawn(move || {
            if let Some(stderr) = stderr {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if echo {
                        let _ = tx_err.unbounded_send(Event::Line(line));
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
                    let _ = tx.unbounded_send(Event::Line(line));
                }
            }
        }
        let _ = stderr_thread.join();
        let ok = child.wait().map(|status| status.success()).unwrap_or(false);
        let _ = tx.unbounded_send(Event::Done { kind, ok, stdout: collected });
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
    osascript_path("POSIX path of (choose file)")
}

/// 用 AppleScript 開啟原生選資料夾對話框；取消時回傳 None。
pub fn pick_folder() -> Option<String> {
    osascript_path(r#"POSIX path of (choose folder with prompt "選擇 AI 模型的存放位置")"#)
}

fn osascript_path(script: &str) -> Option<String> {
    let output = Command::new("osascript").args(["-e", script]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!path.is_empty()).then_some(path)
}

/// 更改模型存放位置：寫入引擎設定、搬移既有快取，並回傳最新的模型狀態（`--check-models` 輸出）。
pub fn set_model_dir_args(path: &str) -> Vec<String> {
    ["--model-dir", path, "--move-existing-models", "--check-models"]
        .iter()
        .map(|s| s.to_string())
        .collect()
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
        assert_eq!(rows[1].hint.as_deref(), Some("brew install ffmpeg"));
        assert_eq!(rows[0].hint, None);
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
    fn engine_dir_prefers_env_override() {
        let project = Path::new("/work/gpui");
        assert_eq!(
            engine_dir_from(Some("/custom".into()), project),
            PathBuf::from("/custom")
        );
        assert_eq!(engine_dir_from(None, project), PathBuf::from("/work/gpui/engine"));
    }

    #[test]
    fn check_engine_reports_missing_files() {
        let msg = check_engine(Path::new("/definitely/not/here")).expect("should report");
        assert!(msg.contains("transcribe.py"));
        assert!(msg.contains(".venv/bin/python"));
        assert!(msg.contains("啟動.command"));
    }

    #[test]
    fn set_model_dir_args_move_then_report_status() {
        let args = set_model_dir_args("/Volumes/SSD/models");
        assert_eq!(
            args,
            ["--model-dir", "/Volumes/SSD/models", "--move-existing-models", "--check-models"]
        );
    }

    /// 建立假的引擎目錄：`.venv/bin/python` 是一支 shell 腳本，行為由 `body` 決定。
    fn fake_engine(name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("gpui-engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join(".venv/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let py = bin.join("python");
        std::fs::write(&py, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&py, std::fs::Permissions::from_mode(0o755)).unwrap();
        dir
    }

    /// 執行引擎並等到 `Event::Done`，回傳 (是否成功, stdout)。
    fn run_and_wait(engine: &Path) -> (bool, String) {
        use futures::StreamExt;
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        run(engine, Kind::Deps, &["--check-deps"], tx);
        futures::executor::block_on(async {
            while let Some(event) = rx.next().await {
                if let Event::Done { ok, stdout, .. } = event {
                    return (ok, stdout);
                }
            }
            panic!("engine::run 沒有送出 Done");
        })
    }

    #[test]
    fn run_reports_success_and_stdout() {
        let dir = fake_engine("ok", r#"echo "[OK] Apple MLX 運算框架: 已安裝（v0.32.2）""#);
        let (ok, stdout) = run_and_wait(&dir);
        assert!(ok);
        assert_eq!(parse_status(&stdout).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn run_reports_failure_on_nonzero_exit() {
        let dir = fake_engine("fail", "echo partial; exit 3");
        let (ok, stdout) = run_and_wait(&dir);
        assert!(!ok);
        assert_eq!(stdout.trim(), "partial");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn run_reports_failure_when_python_is_missing() {
        let dir = std::env::temp_dir().join(format!("gpui-engine-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (ok, stdout) = run_and_wait(&dir);
        assert!(!ok);
        assert!(stdout.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_model_dir_line() {
        let out = "模型存放目錄：/Users/x/models/huggingface\n[OK] a: b\n";
        assert_eq!(parse_model_dir(out).as_deref(), Some("/Users/x/models/huggingface"));
        assert_eq!(parse_model_dir("[OK] a: b\n"), None);
    }
}
