#!/bin/sh
# Downloads the model for the tags (ADR 0008, ADR 0016) and checks its SHA-256.
# Usage: tools/fetch-tag-model.sh [folder]   (default: target/release)
# Put the file next to the flagged_thumbs program or name it with --tag-model.
set -eu

name="clip-vit-b32-vision-fp16.onnx"
revision="6b7c523703ae26e39be4b03774966f8571c7f523"
url="https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/$revision/onnx/vision_model_fp16.onnx"
sha256="35c4e0fb0aeee527dcde1693520b214a34424a786babd530f35366bad5844efd"
size=176080659

folder="${1:-target/release}"
file="$folder/$name"

checksum_ok() {
    if command -v sha256sum >/dev/null 2>&1; then
        actual="$(sha256sum < "$1" | cut -d ' ' -f 1)"
    else
        actual="$(shasum -a 256 < "$1" | cut -d ' ' -f 1)"
    fi
    [ "$actual" = "$sha256" ]
}

if [ -f "$file" ] && checksum_ok "$file"; then
    echo "$file: already present"
    exit 0
fi

mkdir -p "$folder"
part="$(mktemp "$folder/.$name.XXXXXX")"
trap 'rm -f "$part"' EXIT
trap 'exit 1' HUP INT TERM

curl --fail --silent --show-error --location --retry 3 \
    --proto '=https' --proto-redir '=https' --max-filesize "$size" \
    --output "$part" "$url"

if ! checksum_ok "$part"; then
    echo "$name: wrong SHA-256, nothing was saved" >&2
    exit 1
fi
chmod 644 "$part"
mv "$part" "$file"
echo "$file: downloaded"
