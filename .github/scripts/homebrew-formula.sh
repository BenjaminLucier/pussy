#!/usr/bin/env bash
# Print the Homebrew formula for a release.
# Usage: homebrew-formula.sh VERSION CHECKSUM_DIR
# CHECKSUM_DIR holds the release's pussy-<target>.sha256 files.
set -euo pipefail

version=$1
dir=$2
base="https://github.com/BenjaminLucier/pussy/releases/download/v${version}"

# The upload action writes `<hash> *pussy-<target>.tar.gz` to
# pussy-<target>.sha256. Read them all up front: a failure inside the
# heredoc's $(...) would not stop the script.
sha() {
  local file="$dir/pussy-$1.sha256" hash
  [ -f "$file" ] || { echo "missing $file" >&2; exit 1; }
  hash=$(cut -d ' ' -f 1 < "$file")
  [[ $hash =~ ^[0-9a-f]{64}$ ]] || { echo "no SHA-256 in $file" >&2; exit 1; }
  echo "$hash"
}

mac_arm=$(sha aarch64-apple-darwin)
mac_intel=$(sha x86_64-apple-darwin)
linux_arm=$(sha aarch64-unknown-linux-musl)
linux_intel=$(sha x86_64-unknown-linux-musl)

cat <<FORMULA
class Pussy < Formula
  desc "Cautious cat: exact in a pipe, safe on a terminal"
  homepage "https://github.com/BenjaminLucier/pussy"
  version "${version}"
  license any_of: ["MIT", "Apache-2.0"]

  on_macos do
    on_arm do
      url "${base}/pussy-aarch64-apple-darwin.tar.gz"
      sha256 "${mac_arm}"
    end
    on_intel do
      url "${base}/pussy-x86_64-apple-darwin.tar.gz"
      sha256 "${mac_intel}"
    end
  end

  on_linux do
    on_arm do
      url "${base}/pussy-aarch64-unknown-linux-musl.tar.gz"
      sha256 "${linux_arm}"
    end
    on_intel do
      url "${base}/pussy-x86_64-unknown-linux-musl.tar.gz"
      sha256 "${linux_intel}"
    end
  end

  def install
    bin.install "pussy"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pussy --version")
  end
end
FORMULA
