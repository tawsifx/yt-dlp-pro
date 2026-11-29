class YtDlpPro < Formula
  desc "Self-contained native Rust CLI media downloader with 16-connection parallel download engine"
  homepage "https://github.com/tawsifx/yt-dlp-pro"
  version "0.1.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/tawsifx/yt-dlp-pro/releases/download/v0.1.0/yt-dlp-pro-v0.1.0-aarch64-apple-darwin.tar.gz"
      sha256 "716104c2ffa313924c01f0f40478727f06a75311efe1ad1c0569b26e0e1252da"
    end
    on_intel do
      url "https://github.com/tawsifx/yt-dlp-pro/releases/download/v0.1.0/yt-dlp-pro-v0.1.0-x86_64-apple-darwin.tar.gz"
      sha256 "d4fb07e11a4b5c0412ec20c4df2f5c9a8a4919c38636610a417438fdb7a86c07"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/tawsifx/yt-dlp-pro/releases/download/v0.1.0/yt-dlp-pro-v0.1.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "6225f2d2f8ad0f3d24f35bc1c813567f4246eafc316b0e5984893eafc40e5004"
    end
  end

  def install
    bin.install "yt-dlp-pro"
  end

  test do
    assert_match(/\d{4}\.\d{2}\.\d{2}/, shell_output("#{bin}/yt-dlp-pro --version"))
  end
end
