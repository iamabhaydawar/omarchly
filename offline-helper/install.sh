#!/usr/bin/env bash
# Builds and installs the optional offline transcriber for the current user.
#   offline-helper/install.sh            build, download the model, install
#   offline-helper/install.sh --remove   take it all away again
# Downloads 35 MB from Hugging Face, plus the Rust libraries it's built from.
set -euo pipefail
cd "$(dirname "$0")"

PROGRAM="$HOME/.local/lib/omarchly/omarchly-offline"
MODELS="$HOME/.local/share/omarchly/offline"
# This exact version, checked below.
FROM="https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models"

if [[ "${1:-}" == "--remove" ]]; then
  rm -f "$PROGRAM" "$MODELS/en-ru-uk.tzf" "$MODELS/silero_vad.onnx"
  rmdir "$MODELS" 2>/dev/null || true
  echo "The offline transcriber is gone."
  exit
fi

echo "The offline transcriber contains tinyasr. The program and its speech model are"
echo "licensed under the GPL-3.0 (see offline-helper/LICENSE); Omarchly itself stays MIT."

cargo build --release --locked

mkdir -p "$MODELS"
part=$(mktemp -d "$MODELS/.download-XXXXXX")
trap 'rm -rf "$part"' EXIT
fetch() { # name, sha256 of the download
  [[ -f "$MODELS/$1" ]] && return
  echo "Downloading $1"
  curl -fL --progress-bar -o "$part/$1.gz" "$FROM/$1.gz"
  echo "$2  $part/$1.gz" | sha256sum --check --quiet
  gunzip "$part/$1.gz"
  mv "$part/$1" "$MODELS/$1"
}
fetch silero_vad.onnx 4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13
fetch en-ru-uk.tzf 5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53

install -Dm755 target/release/omarchly-offline "$PROGRAM"
echo
echo "Installed. In Omarchly, open Settings > Models & keys and either turn on"
echo "\"Transcribe offline when the service fails\" or choose tinyasr under Transcription."
