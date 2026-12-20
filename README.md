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
├── packaging/build_app.sh 打包成 .app
├── engine/               Python 轉錄引擎
│   ├── transcribe.py     轉錄主程式（CLI）
│   ├── requirements.in   直接依賴
│   ├── requirements.lock 鎖定版本（安裝用）
│   ├── test/             引擎單元測試
│   ├── .venv/            本機虛擬環境（不進版控）
│   └── models/           模型快取（不進版控）
└── 啟動.command
```

## 打包成 .app

```bash
./packaging/build_app.sh     # 產出 dist/TaiwanSubtitle.app
```

- .app 只含 gpui 執行檔與引擎程式碼（`transcribe.py`、`requirements.lock`），不含 Python、套件與模型。
- 第一次開啟前請先安裝 Python 3.13（`brew install python@3.13`）與 ffmpeg。
- 啟動時會把引擎檔同步到 `~/Library/Application Support/TaiwanSubtitle-gpui/engine/`，並在那裡建立 `.venv`；模型、暫存與設定也都放在這裡。
- 之後在「環境」區按「安裝套件」與「下載模型」即可。
- 未經 Apple 公證：首次開啟請右鍵 → 開啟。

## 引擎位置

依序尋找：

1. 環境變數 `TAIWAN_SUBTITLE_ENGINE`（指向含有 `transcribe.py` 的目錄）
2. 打包版（.app 內執行）：`~/Library/Application Support/TaiwanSubtitle-gpui/engine/`
3. 本專案內的 `engine/`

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

- 尚無 DMG 與公證；.app 為 ad-hoc 簽章。
- 打包版依賴使用者自行安裝的 Python 3.13，路徑寫死在 `src/engine.rs` 的 Homebrew 位置。
- 只支援 Apple Silicon，原因與引擎相同（MLX）。
- 字幕會寫在輸入檔所在的資料夾。
