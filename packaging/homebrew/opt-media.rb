# Formula template for a tap (for example edward-huynh/homebrew-tap).
# Replace url and sha256 with the values of a tagged release, see docs/release.md.
class OptMedia < Formula
  desc "Optimise JPEG, PNG, GIF and WebP images without changing their format"
  homepage "https://github.com/edward-huynh/MED-IA"
  url "https://github.com/edward-huynh/MED-IA/archive/refs/tags/vVERSION.tar.gz"
  sha256 "REPLACE_WITH_TARBALL_SHA256"
  license any_of: ["MIT", "Apache-2.0"]
  head "https://github.com/edward-huynh/MED-IA.git", branch: "main"

  depends_on "cmake" => :build
  depends_on "nasm" => :build
  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args(path: "crates/opt-media-cli")
    bin.install_symlink "opt-media" => "optimize"
  end

  test do
    # 1x1 GIF: valid input that cannot shrink, so the file must come back intact.
    gif = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"
    (testpath/"a.gif").write Base64.decode64(gif)
    system bin/"optimize", "--dry-run", testpath/"a.gif"
    assert_match "opt-media", shell_output("#{bin}/opt-media --version")
    assert_predicate bin/"optimize", :exist?
  end
end
