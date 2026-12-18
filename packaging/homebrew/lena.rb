cask "lena" do
  version "0.1.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"

  url "https://github.com/Zovaris/lena/releases/download/v#{version}/Lena-#{version}-macos-universal.zip"
  name "Lena"
  desc "Terminal with tab groups, split panes and git, Docker and system panels"
  homepage "https://github.com/Zovaris/lena"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :ventura"

  app "Lena.app"

  postflight_steps do
    run "/usr/bin/codesign", args: ["--force", "--deep", "--sign", "-", "{{appdir}}/Lena.app"]
    run "/usr/bin/xattr", args: ["-cr", "{{appdir}}/Lena.app"]
  end

  zap trash: [
    "~/.config/lena",
    "~/Library/Application Support/lena",
    "~/Library/Caches/com.justcallmebryan.lena",
    "~/Library/Preferences/com.justcallmebryan.lena.plist",
    "~/Library/Saved Application State/com.justcallmebryan.lena.savedState",
  ]

  caveats <<~EOS
    Lena is not notarized yet. The cask ad-hoc codesigns it and strips the
    quarantine attribute on install. If macOS still refuses to open it, run:

      codesign --force --deep --sign - #{appdir}/Lena.app
      xattr -cr #{appdir}/Lena.app
  EOS
end
