# 字幕轉錄工具

把**台灣影片或音訊**（廣東話、台語、華語）轉成**繁體中文字幕**（`.srt`），
同時輸出逐字稿（`.txt`）與時間戳資料（`.json`）。全部在你的 Mac 上執行，不需要上傳檔案。

## 來源與授權

本專案 fork 自上游專案 <https://github.com/appfromapexxx/taiwan-subtitle>（由 appfromape 建立）。
上游專案**沒有標示授權條款**，本專案沿用其程式碼，因此**授權尚未確定**：使用、修改或散布前，請先取得原作者的同意。本專案不另外指定授權。

GUI 版（Python + CustomTkinter）維護於 <https://github.com/Vincent8216/taiwan-subtitle-gui>。
本專案是以 gpui 重寫介面，轉錄引擎（`engine/transcribe.py`）沿用 GUI 版的程式碼。

## 適用環境

- **Apple Silicon Mac**（M1 / M2 / M3 / M4 系列）。Intel Mac 不支援。
- macOS 15.0 以上（目前鎖定的 MLX 0.32.2 安裝檔只提供 macOS 15 以上）
- 需要足夠的磁碟空間（AI 模型約 2.4 GB）
- 第一次安裝需要網路

---

## 第一次使用（照順序做，只做一次）

### 1. 安裝 Homebrew（已有可跳過）

打開「終端機」，貼上：

```bash
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
```

### 2. 安裝 Python 3.13 與 ffmpeg

```bash
brew install python@3.13 ffmpeg
```

### 3. 安裝 Rust

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

出現選項時直接按 Enter（選預設安裝）。完成後**關掉終端機再重新開啟**。

### 4. 取得程式

下載本專案的 zip 並解壓縮，或用 git 下載：

```bash
git clone https://github.com/Vincent8216/taiwan-subtitle-gpui.git
cd taiwan-subtitle-gpui
```

### 5. 啟動

在 Finder 裡**雙擊 `啟動.command`**。

- 第一次會自動建立 Python 環境、安裝套件、編譯程式，需要一段時間（依網路與機器而定），請等它跑完。
- 終端機會顯示進度。看到字幕轉錄的視窗出現就成功了。
- 如果 macOS 說「無法打開，因為無法驗證開發者」：**右鍵點 `啟動.command` → 開啟**。

### 6. 準備模型

視窗裡的「環境」區會顯示兩項狀態：

| 項目 | 就緒的樣子 | 沒就緒怎麼辦 |
|------|-----------|-------------|
| 系統套件 | 全部就緒（8/8） | 依該列的「解法」處理；Python 套件缺少時按「安裝套件」 |
| AI 語音模型 | 全部就緒（2/2） | 按「下載模型」（約 2.4 GB，需要網路） |

模型會存到「存放位置」那一行顯示的資料夾。想換位置就按「更改位置…」，既有的模型會一起搬過去，不用重下載。

### 7. 轉錄

1. 兩項都就緒後，按「選擇影音檔並開始轉錄…」。
2. 選擇影片或音訊檔（mp4、mov、mkv、mp3、wav、m4a 等）。
3. 等待進度條跑完。所需時間依音訊長度與機器而定，可在「記錄」區看到目前進度。
4. 字幕會存在**影音檔的同一個資料夾**，檔名相同、副檔名為 `.srt`、`.txt`、`.json`。

---

## 之後使用

雙擊 `啟動.command` 即可。它會自動檢查環境，有需要才會重新安裝。

---

## 出現問題？先看這裡

視窗頂部的紅色提示會說明原因與解法；詳細錯誤在視窗底部的「記錄」（按「顯示記錄」）。

| 症狀 | 原因 | 解法 |
|------|------|------|
| 雙擊後 macOS 說無法驗證開發者 | 未經 Apple 公證 | 右鍵 `啟動.command` → 開啟 |
| 「本程式只支援 Apple Silicon」 | 機型是 Intel | 本程式無法在 Intel Mac 執行 |
| 「找不到 Rust（cargo）」 | 沒安裝 Rust | 執行第 3 步，完成後重新開啟 `啟動.command` |
| 「找不到 Python 3.13」 | 沒安裝或 Homebrew 版本不同 | `brew install python@3.13` |
| 「找不到 ffmpeg」或系統套件列顯示 ffmpeg 缺少 | 沒安裝 ffmpeg | `brew install ffmpeg`，然後關閉程式並重新雙擊 `啟動.command` |
| 「Python 套件安裝失敗」 | 網路不穩或中斷 | 確認網路後重新雙擊 `啟動.command` |
| 「引擎無法執行」 | 環境沒有建立或被刪除 | 雙擊 `啟動.command` 重新建立 |
| 「模型下載失敗」 | 網路中斷或磁碟空間不足（需約 2.4 GB） | 確認網路與空間後再按一次「下載模型」 |
| 「無法更改模型位置」，且說明提到「快取的內部資料夾」 | 選到了 `hub` 或 `models--…` 開頭的資料夾 | 改選它的上一層，例如 `…/huggingface` |
| 「無法更改模型位置」，其他訊息 | 目標資料夾已有模型，或沒有寫入權限 | 改選空資料夾，或換一個有權限的位置 |
| 模型一直顯示缺少，但已經下載過 | 「存放位置」指到別的資料夾 | 按「更改位置…」，選到含有 `hub` 的上一層資料夾 |
| 「轉錄失敗」 | ffmpeg 沒裝、檔案損毀或格式不支援 | 先確認 ffmpeg 已安裝；用播放器確認檔案能正常播放後再試 |
| 字幕時間不準或漏字 | 錄音品質、口音、背景音影響辨識 | 字幕可用文字編輯器手動調整；原始音質越好越準 |
| 轉錄很慢 | 音訊長、磁碟慢（外接 USB 更慢） | 正常現象，請耐心等待；可在記錄區看到進度 |

---

## 已知限制

- 只支援 **Apple Silicon** Mac（語音模型依賴 MLX 框架）。
- 不支援即時轉錄（邊錄邊轉）。
- 尚未公證，首次開啟需要右鍵 → 開啟。

---

## 給開發者

### 目錄

```
taiwan-subtitle-gpui/
├── 啟動.command          一鍵啟動（檢查環境、安裝套件、執行程式）
├── src/                  gpui 介面（main.rs）與引擎呼叫（engine.rs）
└── engine/               Python 轉錄引擎
    ├── transcribe.py     轉錄主程式（也可單獨當 CLI 使用）
    ├── requirements.in   直接依賴
    ├── requirements.lock 鎖定版本（安裝用）
    ├── test/             引擎單元測試
    ├── .venv/            虛擬環境（不進版控）
    ├── config.json       使用者設定，例如模型位置（不進版控）
    ├── tmp/              執行期暫存（不進版控）
    └── models/           模型快取，約 2.4 GB（不進版控）
```

### 指定其他引擎目錄

```bash
TAIWAN_SUBTITLE_ENGINE=/path/to/engine ./啟動.command
```

### 重建環境

```bash
rm -rf engine/.venv && ./啟動.command
```

### 測試

```bash
# 介面（Rust）
cargo test
cargo clippy --all-targets

# 引擎（Python）
cd engine
PYTHONPATH=. .venv/bin/python -m unittest discover -s test -p 'test_*.py'
```
