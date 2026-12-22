#!/bin/bash
# 雙擊即可啟動。第一次會自動建立環境（需要網路，約數分鐘），之後直接開啟。
cd "$(dirname "$0")" || exit 1
export PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"

# 出錯時停在視窗裡，讓使用者看得到原因與解法。
die() {
    echo
    echo "❌ $1"
    echo "   解法：$2"
    echo
    read -r -p "按 Enter 關閉視窗…" _
    exit 1
}

echo "== 字幕轉錄工具：檢查環境 =="

[ "$(uname -m)" = "arm64" ] || die "這台 Mac 不是 Apple Silicon（M1/M2/M3…）。" \
    "本程式只支援 Apple Silicon 的 Mac，無法在此機型執行。"

command -v cargo >/dev/null || die "找不到 Rust（cargo）。" \
    "到 https://rustup.rs 安裝，裝完後重新雙擊本檔案。"

PY=/opt/homebrew/bin/python3.13
[ -x "$PY" ] || PY=/usr/local/bin/python3.13
[ -x "$PY" ] || die "找不到 Python 3.13。" \
    "在終端機執行：brew install python@3.13（沒有 Homebrew 請先到 https://brew.sh 安裝）。"

command -v ffmpeg >/dev/null || die "找不到 ffmpeg。" \
    "在終端機執行：brew install ffmpeg"

if [ ! -x engine/.venv/bin/python ]; then
    echo "第一次執行：建立 Python 環境…"
    "$PY" -m venv engine/.venv || die "無法建立 Python 環境。" \
        "請確認 $PY 可以執行，並刪除 engine/.venv 資料夾後重試。"
fi

# 套件清單有變動（或第一次）時才安裝；沒變動就略過，啟動更快。
STAMP=engine/.venv/.requirements-installed
if ! cmp -s engine/requirements.lock "$STAMP" 2>/dev/null; then
    echo "安裝 / 更新 Python 套件（需要網路，第一次約數分鐘）…"
    engine/.venv/bin/python -m pip install --upgrade pip --quiet \
        && engine/.venv/bin/python -m pip install -q -r engine/requirements.lock \
        || die "Python 套件安裝失敗。" \
               "請確認網路連線後重新雙擊本檔案。詳細錯誤見上方輸出。"
    cp engine/requirements.lock "$STAMP"
fi

echo "== 啟動視窗（第一次編譯約 1～2 分鐘，請稍候）=="
cargo run --quiet
rc=$?
# 130 / 143 是 SIGINT / SIGTERM（Ctrl-C、關閉終端機）造成的中止，不算錯誤；
# 其他訊號（例如 134 SIGABRT、139 SIGSEGV）是程式崩潰，要讓使用者看到。
if [ "$rc" -ne 0 ] && [ "$rc" -ne 130 ] && [ "$rc" -ne 143 ]; then
    die "程式無法編譯或執行。" "詳細錯誤見上方輸出；若是 Rust 相關錯誤，請更新 Rust：rustup update"
fi
