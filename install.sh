#!/bin/sh
# Installs the `pair` command for you, the current user. Nothing else:
#   - downloads one program from this release on GitHub and checks its SHA-256
#   - puts it in a folder of yours that is on your PATH (~/.local/bin, ~/bin),
#     or in the folder you name: sh install.sh FOLDER
# It does not use sudo, and does not change your shell's or your agents'
# settings. `pair setup` does the second, and can show you first.
#
# https://github.com/neilberget/pair
set -eu

version='@VERSION@'
checksums='
@CHECKSUMS@
'

fail() {
  echo "pair was not installed: $*" >&2
  exit 1
}

on_path() {
  case ":$PATH:" in *":$1:"*) ;; *) return 1 ;; esac
}

# The folder with every link followed, also when the end of it is not there yet.
physical() (
  folder=$1
  rest=
  while [ ! -d "$folder" ]; do
    rest=/$(basename "$folder")$rest
    folder=$(dirname "$folder")
  done
  echo "$(cd -P "$folder" && pwd -P)$rest"
)

# Looks inside the file: running a program we do not know is no way to ask.
is_pair() {
  grep -q 'let two coding agents on one computer message each other' "$1" 2>/dev/null
}

main() {
  case "$version" in @*) fail "this is the template. Get install.sh from a release" ;; esac

  case "$(uname -s)" in
    Darwin) system=apple-darwin ;;
    Linux) system=unknown-linux-musl ;;
    *) fail "there is no build for $(uname -s). It runs on macOS, Linux and WSL" ;;
  esac
  case "$(uname -m)" in
    arm64 | aarch64) machine=aarch64 ;;
    x86_64 | amd64) machine=x86_64 ;;
    *) fail "there is no build for $(uname -m)" ;;
  esac
  name="pair-$machine-$system"
  wanted=$(echo "$checksums" | awk -v name="$name" '$2 == name { print $1 }')
  [ -n "$wanted" ] || fail "this release has no $name"

  existing=$(command -v pair || true)
  if [ -n "$existing" ] && ! is_pair "$existing"; then
    fail "you already have another program called pair: $existing"
  fi
  if [ $# -gt 0 ]; then
    folder=$1
  elif [ -n "$existing" ]; then
    folder=$(dirname "$existing")
  elif ! on_path "$HOME/.local/bin" && on_path "$HOME/bin"; then
    folder=$HOME/bin
  else
    folder=$HOME/.local/bin
  fi
  if [ $# -eq 0 ]; then
    case "$(physical "$folder")/" in
      "$(physical "$HOME")"/*) ;;
      *) fail "$folder leads outside your home folder. If that is where you want it: sh install.sh $folder" ;;
    esac
  fi
  if [ -e "$folder/pair" ] && ! is_pair "$folder/pair"; then
    fail "$folder/pair is another program"
  fi

  mkdir -p "$folder"
  # Beside its destination, so that the last step is a rename.
  new=$(mktemp "$folder/.pair.XXXXXX")
  trap 'rm -f "$new"' EXIT
  curl --proto '=https' --tlsv1.2 -fsSL -o "$new" \
    "https://github.com/neilberget/pair/releases/download/v$version/$name" ||
    fail "the download did not work"
  if command -v sha256sum >/dev/null; then
    got=$(sha256sum "$new")
  else
    got=$(shasum -a 256 "$new")
  fi
  [ "${got%% *}" = "$wanted" ] || fail "the download is not the file this release was made with"
  chmod 755 "$new"
  installed=$("$new" --version) || fail "the program does not run on this computer"
  mv -f "$new" "$folder/pair"

  echo "Installed $installed as $folder/pair"
  if ! on_path "$folder"; then
    echo "$folder is not on your PATH yet. Add this line to your shell's startup file and open a new terminal:"
    echo "  export PATH=\"$folder:\$PATH\""
    echo "Next: PATH=\"$folder:\$PATH\" pair setup --dry-run"
    return
  elif [ "$(command -v pair)" != "$folder/pair" ]; then
    echo "Note: your shell finds $(command -v pair) first."
  fi
  echo "Next: pair setup --dry-run"
}

# Last, so that a download that was cut short does nothing.
main "$@"
