class Meow < Formula
  desc "Fast, modal terminal text editor inspired by Neovim built with Rust"
  homepage "https://github.com/heisenberg-611/Rust-Text-Editor"
  url "https://github.com/heisenberg-611/Rust-Text-Editor/archive/refs/tags/v3.1416.0.tar.gz"
  # To calculate: curl -sL https://github.com/heisenberg-611/Rust-Text-Editor/archive/refs/tags/v3.1416.0.tar.gz | shasum -a 256
  sha256 "REPLACE_WITH_RELEASE_TARBALL_SHA256"
  license "Apache-2.0"
  head "https://github.com/heisenberg-611/Rust-Text-Editor.git", branch: "master"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    assert_predicate bin/"meow", :exist?
  end
end
