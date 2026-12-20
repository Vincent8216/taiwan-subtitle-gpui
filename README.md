# taiwan-subtitle-gpui

台灣影片 / 音訊 → 繁體中文字幕（`.srt`）的原生 GUI（[gpui-kit](https://crates.io/crates/gpui-kit)）。
本專案自帶轉錄引擎（`engine/`），不需要其他專案即可獨立運作。

- 檢查 / 安裝系統套件（ffmpeg 等）與 Python 套件
- 檢查 / 下載 AI 語音模型
- 選擇影音檔、執行轉錄、顯示進度與結果

## 需求

- Apple Silicon Mac、macOS 12.0+（MLX 只支援 Apple Silicon）
- Rust 工具鏈（`cargo`）
- Python 3.13（Homebrew：`brew install python@3.13`）
- ffmpeg（`brew install ffmpeg`）

## 第一次使用

```bash
cd engine
/opt/homebrew/bin/python3.13 -m venv .venv
.venv/bin/python -m pip install --upgrade pip
.venv/bin/python -m pip install -r requirements.lock
cd ..
cargo run
```

啟動後到「環境」區確認套件與模型都已就緒；缺的模型按「下載模型」即可（約 2.4 GB）。

## 執行

```bash
cargo run            # 或雙擊 啟動.command
```

## 目錄結構

```
taiwan-subtitle-gpui/
├── src/                  gpui 介面與引擎呼叫
├── engine/               Python 轉錄引擎
│   ├── transcribe.py     轉錄主程式（CLI）
│   ├── requirements.in   直接依賴
│   ├── requirements.lock 鎖定版本（安裝用）
│   ├── test/             引擎單元測試
│   ├── .venv/            本機虛擬環境（不進版控）
│   └── models/           模型快取（不進版控）
└── 啟動.command
```

## 引擎位置

依序尋找：

1. 環境變數 `TAIWAN_SUBTITLE_ENGINE`（指向含有 `transcribe.py` 的目錄）
2. 本專案內的 `engine/`

若引擎缺少 `transcribe.py` 或 `.venv/bin/python`，記錄區會顯示說明。

## 測試

```bash
# 介面（Rust）
cargo test
cargo clippy --all-targets

# 引擎（Python）
cd engine
PYTHONPATH=. .venv/bin/python -m unittest discover -s test -p 'test_*.py'
```

## 已知限制

- 尚無打包流程（`.app` / DMG）；目前只能從原始碼執行。
- 只支援 Apple Silicon，原因與引擎相同（MLX）。
- 字幕會寫在輸入檔所在的資料夾。
