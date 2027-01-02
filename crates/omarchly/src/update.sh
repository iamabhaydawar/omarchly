#!/usr/bin/env bash
# Installs the newest version on GitHub. The dashboard's "Update now" runs
# this in a terminal, with the folder Omarchly was installed from, after
# fetching that version into refs/omarchly/latest.
set -euo pipefail
src=$1
new=refs/omarchly/latest
copy=""

finish() {
  code=$?
  if [[ -n $copy ]]; then
    git -C "$src" worktree remove --force "$copy" 2>/dev/null || true
  fi
  echo
  if ((code == 0)); then
    echo "Omarchly is updated to $(git -C "$src" log -1 --format='%h, %s' "$new")."
  else
    echo "The update stopped. The message above says why."
  fi
  read -r -p "Press Enter to close. " || true
}
trap finish EXIT

cd "$src"
main=$(git symbolic-ref --quiet --short refs/remotes/origin/HEAD || echo origin/main)
if [[ $(git branch --show-current) == "${main#origin/}" && -z $(git status --porcelain --untracked-files=no) ]] &&
  git merge --ff-only "$new"; then
  ./install.sh
else
  # Someone is working in this folder: leave it as it is, and build a copy.
  echo "$src has its own changes, so it stays as it is. Building in a separate copy."
  mkdir -p "${XDG_CACHE_HOME:-$HOME/.cache}"
  copy=$(mktemp -d "${XDG_CACHE_HOME:-$HOME/.cache}/omarchly-update.XXXXXX")
  git worktree add --detach "$copy" "$new"
  cd "$copy"
  ./install.sh
  cd "$src"
fi
