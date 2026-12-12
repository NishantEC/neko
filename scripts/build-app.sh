#!/bin/bash
# Builds Neko.app: the app and the daemon beside it, signed, with the version and commit in Info.plist.
#
# Signing: with the identity in $NEKO_SIGN_IDENTITY, or else the first line of ~/.config/neko/sign-identity (a codesigning
# identity's name or SHA-1 from `security find-identity -v -p codesigning`; kept outside the repository). A stable identity lets
# macOS remember the person's answers (folder access, notifications) across builds. With none, the bundle is signed ad hoc, and
# macOS sees each build as a new app and asks again.
#
#   scripts/build-app.sh [OUT_DIR]         (default: $NEKO_TARGET/bundle; prints the bundle's path)
#   scripts/build-app.sh --dev [OUT_DIR]   a development bundle: the debug build, named "Neko Dev" with its own bundle id, so it
#                                          has its own notification permission and never stands in for an installed Neko
#                                          (default: $NEKO_TARGET/bundle-dev)
#
# Nothing is installed: scripts/install.sh does that.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
target="${NEKO_TARGET:-$HOME/Library/Caches/neko/target}"
profile=release; bundle_id=dev.neko.app; bundle_name=Neko; default_out="$target/bundle"
if [[ "${1:-}" == "--dev" ]]; then
  shift
  profile=debug; bundle_id=dev.neko.app.dev; bundle_name="Neko Dev"; default_out="$target/bundle-dev"
fi
out="${1:-$default_out}"
version="$(sed -nE 's/^version = "([^"]+)"/\1/p' "$root/apps/neko/Cargo.toml" | head -n 1)"
commit="$(git -C "$root" rev-parse HEAD 2>/dev/null || echo unknown)"
if [[ -n "$(git -C "$root" status --porcelain 2>/dev/null)" ]]; then commit="$commit-dirty"; fi

flag=(); [[ "$profile" == release ]] && flag=(--release)
CARGO_TARGET_DIR="$target/core" cargo build ${flag[@]+"${flag[@]}"} --manifest-path "$root/Cargo.toml" -p neko-daemon
CARGO_TARGET_DIR="$target/app" cargo build ${flag[@]+"${flag[@]}"} --manifest-path "$root/apps/neko/Cargo.toml"

app="$out/Neko.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/app/$profile/neko" "$app/Contents/MacOS/neko"
cp "$target/core/$profile/neko-daemon" "$app/Contents/MacOS/neko-daemon"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleName</key><string>$bundle_name</string>
  <key>CFBundleDisplayName</key><string>$bundle_name</string>
  <key>CFBundleExecutable</key><string>neko</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NekoGitCommit</key><string>$commit</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>$bundle_id</string>
      <key>CFBundleURLSchemes</key><array><string>neko</string></array>
    </dict>
  </array>
  <key>NSHumanReadableCopyright</key><string>Copyright © 2026 The Neko authors. Released under the MIT License.</string>
</dict>
</plist>
PLIST
cp "$root/LICENSE" "$root/NOTICE" "$app/Contents/Resources/"
cp -R "$root/THIRD_PARTY_LICENSES" "$app/Contents/Resources/"
# The cats' illustrations, byte for byte (their embedded content credentials must stay; apps/neko/assets/cats/README.md).
mkdir -p "$app/Contents/Resources/cats"
cp "$root"/apps/neko/assets/cats/*.png "$root/apps/neko/assets/cats/README.md" "$app/Contents/Resources/cats/"
python3 "$root/scripts/licenses.py" --texts "$app/Contents/Resources/THIRD_PARTY_LICENSES/crate-licences.txt" >/dev/null
plutil -lint "$app/Contents/Info.plist" >/dev/null
# The daemon first, then the bundle around it.
identity="${NEKO_SIGN_IDENTITY:-}"
if [[ -z "$identity" && -f "$HOME/.config/neko/sign-identity" ]]; then identity="$(head -n 1 "$HOME/.config/neko/sign-identity")"; fi
if [[ -n "$identity" ]] && ! security find-identity -v -p codesigning | grep -cF -- "$identity" >/dev/null; then
  echo "build-app: signing identity not found in the keychain; signing ad hoc" >&2
  identity=""
fi
codesign --force --sign "${identity:--}" --timestamp=none "$app/Contents/MacOS/neko-daemon"
codesign --force --sign "${identity:--}" --timestamp=none "$app"
codesign --verify --strict "$app"
echo "$app"
