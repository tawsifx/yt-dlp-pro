class YtDlpPro < Formula
  desc "Self-contained native Rust CLI media downloader with 16-connection parallel download engine"
  homepage "https://github.com/tawsifx/yt-dlp-pro"
  version "0.1.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/tawsifx/yt-dlp-pro/releases/download/v0.1.0/yt-dlp-pro-v0.1.0-aarch64-apple-darwin.tar.gz"
      sha256 "REPLACE_WITH_ARM64_MACOS_SHA256"
    end
    on_intel do
      url "https://github.com/tawsifx/yt-dlp-pro/releases/download/v0.1.0/yt-dlp-pro-v0.1.0-x86_64-apple-darwin.tar.gz"
      sha256 "REPLACE_WITH_X86_64_MACOS_SHA256"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/tawsifx/yt-dlp-pro/releases/download/v0.1.0/yt-dlp-pro-v0.1.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "REPLACE_WITH_X86_64_LINUX_SHA256"
    end
  end

  def install
    bin.install "yt-dlp-pro"
  end

  test do
    assert_match(/\d{4}\.\d{2}\.\d{2}/, shell_output("#{bin}/yt-dlp-pro --version"))
  end
end
