#!/bin/bash
# Lets installed Flatpaks update themselves from a repository on GitHub Pages.
#   updates.sh sign <file.flatpak>            adds the repository's address and key
#   updates.sh site <file.flatpak> <folder>   makes the website that holds it
# KEY is the armoured private key. Without it nothing is changed, and it says so.
set -euo pipefail
app=io.github.flickwire.ThunderBrigade
url=${URL:-https://flickwire.github.io/Thunder-Brigade/repo}
[ -n "${KEY:-}" ] || { echo "No signing key, so no automatic updates"; exit 0; }

work=$(mktemp -d)
trap 'gpgconf --kill gpg-agent || true; rm -rf "$work"' EXIT
export GNUPGHOME=$work/keys
mkdir -m 700 "$GNUPGHOME"
gpg --batch --quiet --import <<< "$KEY"
id=$(gpg --batch --list-secret-keys --with-colons | awk -F: '/^fpr/ { print $10; exit }')
sign=(--gpg-sign="$id" --gpg-homedir="$GNUPGHOME")

# Each repository is made afresh and holds only the newest version.
repo=$work/repo
ostree --repo="$repo" init --mode=archive
flatpak build-import-bundle "${sign[@]}" "$repo" "$2"
ref=$(ostree --repo="$repo" refs --list "app/$app")
case $1 in
sign)
    gpg --batch --export "$id" > "$work/public.gpg"
    flatpak build-bundle --repo-url="$url" --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo --gpg-keys="$work/public.gpg" "$repo" "$work/new.flatpak" "$app" "${ref##*/}"
    mv "$work/new.flatpak" "$2" ;;
site)
    flatpak build-update-repo --title="Thunder Brigade" --default-branch="${ref##*/}" "${sign[@]}" "$repo"
    mkdir -p "$3"
    cp -r "$repo" "$3/repo"
    # Adding this repository by name lets app stores show the game and update it.
    # They leave out what was installed from a file alone.
    key=$(gpg --batch --export "$id" | base64 -w0)
    about="Title=Thunder Brigade
Url=$url/
Homepage=https://github.com/Flickwire/Thunder-Brigade
Icon=https://raw.githubusercontent.com/Flickwire/Thunder-Brigade/main/packaging/thunder-brigade.png
GPGKey=$key"
    printf '[Flatpak Repo]\n%s\nComment=Unofficial engine for the 1998 hovertank game\nDefaultBranch=%s\n' "$about" "${ref##*/}" > "$3/thunderbrigade.flatpakrepo"
    printf '[Flatpak Ref]\n%s\nName=%s\nBranch=%s\nIsRuntime=false\nSuggestRemoteName=thunderbrigade\nRuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo\n' "$about" "$app" "${ref##*/}" > "$3/thunderbrigade.flatpakref"
    echo '<!doctype html><meta charset="utf-8"><title>Thunder Brigade</title><meta http-equiv="refresh" content="0; url=https://github.com/Flickwire/Thunder-Brigade"><a href="https://github.com/Flickwire/Thunder-Brigade">Thunder Brigade</a>' > "$3/index.html" ;;
esac
