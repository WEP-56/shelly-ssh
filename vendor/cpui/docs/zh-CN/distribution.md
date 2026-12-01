# 分发

[English](../distribution.md) | 简体中文

本文说明如何把 CPUI 应用打包成可供分发的安装包。CPUI 本身不负责打包。桌面平台使用 [cargo-packager](https://github.com/crabnebula-dev/cargo-packager)，它可以生成：

- macOS 上的 `.app` 和 `.dmg`
- Windows 上的 `.exe`（NSIS）和 `.msi`（WiX）
- Linux 上的 `.deb`、AppImage 和 Pacman 包

本文还涵盖代码签名和 macOS 公证。示例打包的是 `dirsize`，一个用 CPUI 编写的磁盘占用查看工具。iOS 和 Android 分别见第 6、7 节。

## 1. 打包之前

### 发布构建

CPUI 应用只有一个可执行文件，不附带其他文件：字体取自系统，图标在代码中绘制。下面的发布配置可以减小文件体积：

```toml
[profile.release]
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"
```

使用该配置时，`hello` 示例小于 2 MB。`panic = "abort"` 是可选的；应用需要捕获 panic 时请去掉该项。

### Windows 上不显示控制台窗口

在 Windows 上，Rust 可执行文件如果没有声明图形界面子系统，启动时会打开控制台窗口。将下面示例的第一行加到 `main.rs` 开头。调试构建仍保留控制台，因此 `eprintln!` 的输出依然可见：

```rust,no_run
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cpui::{App, Options, Ui};

struct Notes;

impl App for Notes {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.text("你好");
    }
}

fn main() -> Result<(), cpui::Error> {
    cpui::run(Options::new("笔记"), Notes)
}
```

### 图标

应用有两种图标：

- **应用图标**：显示在访达、开始菜单、任务栏和启动器中。它属于安装包的一部分，需要写入打包配置（第 2 节）。
- **窗口图标**：显示在 Windows 和 Linux 的标题栏上，通过 `Options::icon` 设置。macOS 没有窗口图标，显示的是应用图标。

制作应用图标：

1. 准备一张正方形 PNG，至少 512×512 像素。
2. 为 macOS 生成 `.icns`，为 Windows 生成 `.ico`。任意图标生成工具都能从 PNG 生成这两种文件。在 Mac 上使用系统自带工具即可：用 `sips` 将 PNG 缩放到 `icon.iconset` 文件夹中，再运行 `iconutil -c icns icon.iconset`。
3. Linux 还需列出 128、256 和 512 像素的 PNG。Linux 包按尺寸分别安装每张 PNG，而启动器回退使用的图标主题中没有 1024 像素的目录。

窗口图标：在其他图标旁放一张小尺寸 PNG，启用 `png` 特性后解码：

```rust
use cpui::{Bitmap, Options};

// 在 `main` 中：`with_window_icon(options, include_bytes!("../icons/window.png"))`。
# #[cfg(feature = "png")]
fn with_window_icon(options: Options, png: &[u8]) -> Options {
    match Bitmap::from_png(png) {
        Ok(icon) => options.icon(icon),
        // 图标损坏不应妨碍应用启动。
        Err(_) => options,
    }
}
```

## 2. 配置 cargo-packager

安装一次即可：

```sh
cargo install cargo-packager --locked
```

配置写在应用 `Cargo.toml` 的 `[package.metadata.packager]` 下，也可以写在同目录的 `Packager.toml` 中。`dirsize` 的配置如下：

```toml
[package.metadata.packager]
product-name = "DirSize"
identifier = "dev.example.dirsize"
description = "See which folders take up disk space."
long-description = """
DirSize scans a folder in the background and lists what each item inside takes up, largest
first. Open a folder to look inside it, or reveal an item in the file manager."""
authors = ["Example"]
category = "Utility"
icons = [
    "icons/128x128.png", "icons/256x256.png", "icons/512x512.png", "icons/icon.png",
    "icons/icon.icns", "icons/icon.ico",
]
before-packaging-command = "cargo build --release -p dirsize"

[package.metadata.packager.macos]
minimum-system-version = "13.0"

[package.metadata.packager.deb]
package-name = "dirsize"
depends = [
    "libx11-6", "libx11-xcb1", "libxcb1", "libxkbcommon0", "libxkbcommon-x11-0",
    "libwayland-client0", "fontconfig",
]
```

- `identifier` 是应用的反向域名标识。macOS 按它保存应用的权限和偏好设置，发布后不要更改。
- 版本号默认取包的 `version`，可在此处设置 `version` 覆盖。
- `before-packaging-command` 负责构建可执行文件。不设置时，cargo-packager 不会执行构建。
- `minimum-system-version` 为 macOS 13，即 CPUI 支持的最低版本。
- `package-name` 是 `apt` 安装和卸载时使用的包名。省略时取 `product-name` 的短横线形式（此处为 `dir-size`），与可执行文件名不同。
- `long-description` 是包管理器显示在单行 `description` 下方的详细说明。

然后执行打包。第一条命令生成当前平台的默认格式，第二条指定格式：

```sh
cargo packager --release -p dirsize
cargo packager --release -p dirsize --formats dmg
```

在 Mac 上使用这份配置运行 `cargo packager --release -p dirsize --formats app,dmg`，生成 `DirSize.app`（2.2 MB）和 `DirSize_0.1.0_aarch64.dmg`（1.2 MB）。磁盘映像中包含应用、「应用程序」文件夹的链接和卷图标。

安装包输出到 `target/release/`；指定 `--target` 时输出到 `target/<目标>/release/`。使用 `--out-dir` 可指定其他目录。

各平台的安装包通常在对应平台上构建：`.dmg` 在 macOS 上，`.msi` 和 `.exe` 在 Windows 上，`.deb` 和 AppImage 在 Linux 上。具备 macOS、Windows 和 Linux 运行器的 CI 服务可在一次运行中全部构建。

## 3. macOS

`--formats app` 生成 `.app` 应用包，`--formats dmg` 生成第 2 节所述的磁盘映像。

### 架构

默认按构建机器的架构打包。要同时支持 Apple 芯片和 Intel 芯片的 Mac，可选择以下方式之一：

- 分别使用 `--target aarch64-apple-darwin` 和 `--target x86_64-apple-darwin` 为每种架构打包。
- 打包前用 `lipo` 将两种架构合并为一个可执行文件。

### 签名和公证

从网络下载的应用如果未经签名和公证，macOS 会拒绝打开。两者都需要付费的 Apple 开发者账号。

1. 在开发者账号中创建 **Developer ID Application** 证书，并安装到登录钥匙串。`security find-identity -v -p codesigning` 可显示证书名称。
2. 将该名称设为签名身份：

   ```toml
   [package.metadata.packager.macos]
   minimum-system-version = "13.0"
   signing-identity = "Developer ID Application: Example Ltd (TEAMID1234)"
   ```

3. 通过环境变量提供公证凭据，从以下三组中选择一组：
   - `APPLE_KEYCHAIN_PROFILE`：用 `xcrun notarytool store-credentials` 保存的配置。
   - `APPLE_API_KEY`、`APPLE_API_ISSUER` 和 `APPLE_API_KEY_PATH`：App Store Connect API 密钥。推荐在 CI 上使用。
   - `APPLE_ID`、`APPLE_PASSWORD`（App 专用密码，不是账号密码）和 `APPLE_TEAM_ID`。

设置签名身份后，cargo-packager 会用强化运行时为应用包签名，提交公证，并将公证票据附加到应用包。没有凭据时，它只签名，输出警告并跳过公证。

CI 运行器没有登录钥匙串。将证书导出为 `.p12` 文件，经 base64 编码后存入 `APPLE_CERTIFICATE`，密码存入 `APPLE_CERTIFICATE_PASSWORD`。

验证结果时运行 `spctl --assess --type execute --verbose DirSize.app`，输出应为 `source=Notarized Developer ID`。

CPUI 不需要权限声明（entitlements），因为它不使用网络、摄像头等受保护的资源。应用使用这些资源时，需另加 `entitlements` 文件。

## 4. Windows

`--formats nsis` 生成安装程序 `.exe`，`--formats wix` 生成 `.msi`。NSIS 安装程序默认仅为当前用户安装，不需要管理员权限。通过组策略部署的企业通常需要 `.msi`。

### 签名

对未签名的安装程序，Windows 会显示 SmartScreen 警告。签名需要向证书颁发机构申请代码签名证书，并添加：

```toml
[package.metadata.packager.windows]
certificate-thumbprint = "A1B2C3D4E5F6..."
digest-algorithm = "sha256"
timestamp-url = "http://timestamp.digicert.com"
```

`certificate-thumbprint` 是用户证书存储中某个证书的 SHA-1 摘要。时间戳使签名在证书过期后仍然有效。

证书保存在云服务或硬件令牌中时，改用 `sign-command`。它调用服务商的签名工具，`%1` 代表待签名的文件：

```toml
[package.metadata.packager.windows]
sign-command = "provider-sign-tool sign --file %1"
```

即使安装程序已签名，新证书仍需经过最初一批下载才能积累 SmartScreen 信誉。

## 5. Linux

`--formats deb` 生成 Debian 和 Ubuntu 的包，`--formats appimage` 生成可在大多数发行版上运行的单个文件，`--formats pacman` 生成 Arch Linux 的包。

### 运行时的库

可执行文件只链接 C 运行时库，窗口相关的库在启动时加载。桌面系统均已安装这些库；精简安装的系统通过第 2 节的 `depends` 列表安装：

| 库 | 用途 | Debian 包 |
|---|---|---|
| `libX11`、`libX11-xcb`、`libxcb` | X11 窗口 | `libx11-6`、`libx11-xcb1`、`libxcb1` |
| `libxkbcommon`、`libxkbcommon-x11` | 键盘布局 | `libxkbcommon0`、`libxkbcommon-x11-0` |
| `libwayland-client` | Wayland 窗口 | `libwayland-client0` |
| `fc-match` | 查找系统字体 | `fontconfig` |

另有两项可选依赖：

- 文件对话框使用 `zenity`（GNOME 等）或 `kdialog`（KDE）。两者均未安装时，`ui.show_file_dialog` 没有结果。
- 显示中日韩文字需要 CJK 字体，例如 `fonts-noto-cjk`。

大多数桌面系统已安装这两项。建议在下载页上注明，而不是将其声明为包依赖。

### glibc 版本

可执行文件只能在 glibc 版本不低于构建环境的系统上运行。CPUI 支持 glibc 2.28，因此发布用的包应在同等年代的发行版上构建，例如 Debian 10 或 AlmaLinux 8，或基于它们的容器。AppImage 同样如此：它打包了其他库，但不包含 glibc。

要查看某次构建所需的 glibc 版本，列出它引用的 glibc 符号版本，其中最高的即为最低要求：

```sh
objdump -T target/release/dirsize | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1
```

### 实际结果

在 `rust:latest` 容器（Debian 13，arm64）中运行 `cargo packager --release -p dirsize --formats deb`，生成 `dirsize_0.1.0_arm64.deb`（2.7 MB），其中包含：

- `/usr/bin` 下的可执行文件
- `/usr/share/applications` 下的 `.desktop` 条目
- `/usr/share/icons/hicolor` 下的图标

控制文件中列出了上述 `depends`。在该容器中构建的可执行文件需要 glibc 2.39，无法在 Debian 12 和 Ubuntu 22.04 上启动，因此发布构建应在较旧的发行版上进行。

## 6. iOS

cargo-packager 不能构建 iOS 应用，需使用 Xcode：Rust 代码编译为静态库，由几行 C 代码调用，再由 Xcode 完成链接、签名和安装。

CPUI 仓库中的 `tools/mobile-gallery/ios` 就是这样的工程，用于构建组件示例集。新建应用时，可复制该工程并修改名称。

与桌面平台的区别：

- 入口是库中的一个函数，而不是 `main`（见下文）。
- 窗口始终占满屏幕。`Options::size`、`position`、`min_size` 和 `icon` 不生效，内容限制在安全区内。
- 文字输入通过系统键盘，包括其输入法。
- 字母键盘的联想和自动更正已关闭。
- 用户通过 CPUI 的触摸编辑菜单粘贴从其他应用复制的文字时，iOS 会请求授权。只有系统自身的编辑菜单和粘贴按钮不会触发该提示。

### 工具

- Xcode。
- [XcodeGen](https://github.com/yonaskolb/XcodeGen)，根据简短的描述文件生成 Xcode 工程：`brew install xcodegen`。
- Rust 目标：`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`。Intel Mac 上的模拟器还需添加 `x86_64-apple-ios`。

### 库

将应用构建为 `staticlib`，并导出一个用于运行应用的函数：

```toml
[lib]
crate-type = ["staticlib"]
```

```rust,ignore
use cpui::{App, Options, Ui};

struct Notes;

impl App for Notes {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.text("你好");
    }
}

#[unsafe(no_mangle)]
extern "C" fn notes_main() {
    if let Err(error) = cpui::run(Options::new("Notes"), Notes) {
        eprintln!("notes: {error}");
    }
}
```

如果 crate 同时面向桌面平台，将这段代码放入 `lib.rs` 并加上 `#[cfg(target_os = "ios")]`，桌面平台仍使用 `main.rs`。如果还面向 Android，需同时列出两种类型：`crate-type = ["cdylib", "staticlib"]`。

### 工程

工程由 crate 旁的三个文件组成：

```text
ios/
  project.yml     工程描述，给 XcodeGen 用
  main.c          入口：调用 notes_main
  build-rust.sh   构建阶段：按 Xcode 正在构建的平台运行 Cargo
```

`main.c` 是应用中唯一的非 Rust 代码：

```c
void notes_main(void);

int main(void) {
    notes_main();
    return 0;
}
```

`project.yml` 中 Rust 应用特有的部分：

```yaml
targets:
  Notes:
    type: application
    platform: iOS
    sources: [main.c]
    settings:
      base:
        PRODUCT_BUNDLE_IDENTIFIER: dev.example.notes
        LIBRARY_SEARCH_PATHS: $(RUST_LIBRARY_DIR)
        OTHER_LDFLAGS: [-lnotes, -liconv, -framework UIKit, -framework Foundation,
          -framework CoreFoundation, -framework CoreGraphics, -framework CoreText,
          -framework QuartzCore, -framework IOSurface]
        ENABLE_USER_SCRIPT_SANDBOXING: false
    preBuildScripts:
      - name: Build the Rust library
        script: '"$SRCROOT/build-rust.sh"'
        basedOnDependencyAnalysis: false
```

- `OTHER_LDFLAGS` 列出 Rust 库及其使用的系统库。运行 `cargo rustc --lib --target aarch64-apple-ios -- --print native-static-libs` 可得到自己 crate 所需的列表。
- 构建阶段在编译前运行。它将 Xcode 的平台和架构映射为 Rust 目标，逐一构建，再合并为一个库。Cargo 需要读写工程以外的文件，因此必须关闭脚本沙盒。
- 全屏应用必须在工程的 `info` 部分设置 `UILaunchScreen`。缺少该项时，iOS 会以带黑边的兼容模式运行应用。
- 部署目标为 16.0，即 CPUI 支持的最低 iOS 版本。Xcode 会将其传给 Cargo。

### 构建和运行

生成工程，然后在 Xcode 中打开并运行：

```sh
cd ios
xcodegen generate                      # 生成 Notes.xcodeproj；改过 project.yml 后重新运行
open Notes.xcodeproj                   # 然后选择模拟器或真机，点运行
```

也可以在命令行中构建，并在模拟器中运行：

```sh
xcodebuild -project Notes.xcodeproj -scheme Notes -configuration Release \
    -sdk iphonesimulator -derivedDataPath build build
xcrun simctl install booted build/Build/Products/Release-iphonesimulator/Notes.app
xcrun simctl launch booted dev.example.notes
```

生成的 `.xcodeproj` 不应纳入版本控制，`project.yml` 才是源文件。

### 装到真机

1. 在 `project.yml` 中将 `DEVELOPMENT_TEAM` 设为团队标识，或在 Xcode 的 Signing & Capabilities 中选择团队。Xcode 随后会创建证书和描述文件，为应用签名并安装。
2. 在设备上启用开发者模式（设置 > 隐私与安全性 > 开发者模式）。

### App Store 和 TestFlight

1. 将应用图标添加为资源目录（一张 1024×1024 的 PNG 即可），并列入 `sources`。
2. 在 Xcode 中选择 Product > Archive。
3. 在 Organizer 窗口中上传归档。

每次上传都需提高 `CFBundleVersion`。

## 7. Android

cargo-packager 同样不能构建 Android 应用，需使用 Gradle：cargo-ndk 将 Rust 代码按 ABI 分别编译为动态库，Gradle 编译 CPUI 的 Java 类，再完成打包、签名和安装。

CPUI 仓库中的 `tools/mobile-gallery/android` 就是这样的工程，用于构建组件示例集。新建应用时，可复制该工程并修改名称。

与桌面平台的区别：

- 入口是库中的 `android_main`，而不是 `main`（见下文）。
- 窗口始终占满屏幕。`Options::size`、`position`、`min_size` 和 `icon` 不生效，内容会避开系统栏、刘海和键盘。
- 应用进入后台时，窗口和渲染器会被释放。界面状态会保留，回到前台时重建窗口。
- 只有清单中的 Activity 为 `dev.cpui.CpuiActivity` 时，文字输入才通过系统键盘及其输入法。使用原生 `NativeActivity` 时仍能收到按键事件，但无法输入拼音等需要组字的文字。
- 字母键盘的联想和自动更正已关闭，与 iOS 相同。
- `ui.show_file_dialog` 暂时没有结果。

### 工具

- Android SDK 命令行工具，并安装以下组件：

  ```sh
  sdkmanager "platform-tools" "platforms;android-36" "build-tools;36.1.0" "ndk;28.2.13676358"
  ```

- JDK 17 或更新版本，用于运行 Gradle。无需单独安装 Gradle：工程自带的包装器会下载它。
- [cargo-ndk](https://github.com/bbqsrc/cargo-ndk)，让 Cargo 使用 NDK 的编译器：`cargo install cargo-ndk`。
- Rust 目标：`rustup target add aarch64-linux-android`。Intel 机器上的模拟器还需添加 `x86_64-linux-android`。

### 库

将应用构建为 `cdylib`，由其 `android_main` 将 Activity 交给 `cpui::run`：

```toml
[lib]
crate-type = ["cdylib"]
```

```rust,ignore
use cpui::{AndroidApp, App, Options, Ui};

struct Notes;

impl App for Notes {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.text("你好");
    }
}

#[unsafe(no_mangle)]
fn android_main(android: AndroidApp) {
    if let Err(error) = cpui::run(android, Options::new("Notes"), Notes) {
        eprintln!("notes: {error}");
    }
}
```

如果 crate 同时面向桌面平台，将这段代码放入 `lib.rs` 并加上 `#[cfg(target_os = "android")]`，桌面平台仍使用 `main.rs`。

### 工程

```text
android/
  settings.gradle.kts、build.gradle.kts、gradle.properties
  gradlew、gradlew.bat、gradle/wrapper/      Gradle 的包装器
  app/
    build.gradle.kts                         应用：标识、版本、Rust 的构建
    src/main/AndroidManifest.xml
    src/main/res/                            图标等资源
```

发布时需要修改的值都在 `app/build.gradle.kts` 中：

```kotlin
android {
    namespace = "dev.example.notes"
    compileSdk = 36
    ndkVersion = "28.2.13676358"
    defaultConfig {
        applicationId = "dev.example.notes"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }
}
```

- `applicationId` 是 Google Play 和系统识别应用的标识，发布后不要更改。
- `versionCode` 每次发布都必须增大。`versionName` 是向用户显示的版本号。
- `minSdk` 26（Android 8）是 CPUI 支持的最低版本。`targetSdk` 应设为最新平台：Google Play 不接受目标平台过旧的应用。

该文件还执行两项 CPUI 应用特有的步骤：

- **最先构建 Rust 库**。一个任务运行 `cargo ndk --target arm64-v8a --platform 26 --output-dir … build --release`，产物随后打入安装包。要构建的 ABI 列在 `gradle.properties` 的 `cpui.abis` 中。
- **编译 CPUI 的 Java 类**，即 `CpuiActivity` 及其输入视图。它们以源码形式随 `cpui` crate 提供，位于 `android/java/` 下。工程通过 `cargo metadata` 查找该 crate 的位置，并将该目录加入源码。

`gradle.properties` 关闭了 Android 插件默认打包的 Kotlin 运行库。该库约 2 MB，不使用 Kotlin 的应用并不需要。

### 清单

```xml
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
  <application android:label="Notes" android:icon="@mipmap/ic_launcher"
      android:extractNativeLibs="false">
    <activity android:name="dev.cpui.CpuiActivity" android:exported="true"
        android:configChanges="orientation|screenSize|screenLayout|smallestScreenSize|keyboard|keyboardHidden|uiMode|density"
        android:windowSoftInputMode="adjustResize">
      <meta-data android:name="android.app.lib_name" android:value="notes"/>
      <intent-filter>
        <action android:name="android.intent.action.MAIN"/>
        <category android:name="android.intent.category.LAUNCHER"/>
      </intent-filter>
    </activity>
  </application>
</manifest>
```

- `android.app.lib_name` 是去掉前缀 `lib` 和后缀 `.so` 的库名。
- `configChanges` 使 Activity 在屏幕旋转、键盘弹出或深浅色模式切换时不被重建。这些变化由 CPUI 自行处理。
- `extractNativeLibs="false"` 使系统直接从安装包映射库文件。Gradle 以不压缩的方式存放该库，并按新设备的 16 KB 内存页对齐，这是 Google Play 的要求。NDK r28 及更新版本构建的库已满足该对齐要求。

### 图标

启动器图标是一个图片资源。将一张正方形 PNG 放在 `app/src/main/res/mipmap-xxxhdpi/ic_launcher.png`（192×192 像素适用于大多数手机）。没有图标时，从清单中删除 `android:icon`，启动器将显示通用图标。

### 构建和运行

使用模拟器，或已启用 USB 调试的设备（设置 > 关于手机，连续点按版本号七次；然后在开发者选项中启用 USB 调试）：

```sh
cd android
./gradlew installDebug
adb shell am start -n dev.example.notes/dev.cpui.CpuiActivity
adb logcat --pid=$(adb shell pidof dev.example.notes)
```

Gradle 通过 `ANDROID_HOME` 或 `local.properties` 中的 `sdk.dir` 查找 SDK，该文件由 Android Studio 写入。也可以在 Android Studio 中打开该工程。

### 发布签名

每个安装包都必须签名。调试构建使用 `~/.android/debug.keystore` 中的调试密钥。发布时需创建一次密钥并妥善保管，因为后续更新必须使用同一密钥签名：

```sh
keytool -genkeypair -keystore release.jks -alias notes -keyalg RSA -keysize 2048 -validity 10000
```

在工程旁的 `keystore.properties` 文件中指定该密钥；该文件存在时，构建会读取它。该文件和密钥均不应纳入版本控制：

```properties
storeFile=release.jks
storePassword=…
keyAlias=notes
keyPassword=…
```

然后构建发布包：

```sh
./gradlew assembleRelease     # app/build/outputs/apk/release/app-release.apk
```

直接下载 APK 的用户需要在 Android 提示时允许从该来源安装。

### Google Play

Google Play 只接受 Android App Bundle，不接受 APK：

```sh
./gradlew bundleRelease       # app/build/outputs/bundle/release/app-release.aab
```

在 Play Console 中上传该文件。分发给用户的安装包由 Play 签名。

## 8. 发布之前

- 提高 `Cargo.toml` 中的 `version`。安装包、`.app` 应用包和安装程序的版本号均取自该字段。Android 上提高 `app/build.gradle.kts` 中的 `versionCode` 和 `versionName`。iOS 上提高 `project.yml` 中的 `CFBundleShortVersionString` 和 `CFBundleVersion`。
- 在从未安装过开发构建的干净机器或虚拟机上逐一安装每个包。从访达、开始菜单或启动器启动应用，而不是从终端启动。
- 在 macOS 上，先通过浏览器下载 `.dmg` 再打开。这样文件会带有隔离标记，从而触发公证检查。
- 附上依赖的许可声明。CPUI 及其依赖的 crate 均采用宽松许可（MIT、Apache-2.0、BSD、Zlib、Unicode-3.0 等），这些许可要求在分发的程序中附带版权和许可文本。用 [cargo-about](https://github.com/EmbarkStudios/cargo-about) 生成许可清单，随应用一起分发，例如放在安装包中或「关于」窗口里：

  ```sh
  cargo install --locked cargo-about --features cli
  cargo about init
  cargo about generate about.hbs > THIRD-PARTY-LICENSES.html
  ```

  应用内嵌的字体有各自的许可，通常是 SIL 开放字体许可，同样需要附上。
- CPUI 不负责已安装应用的原地更新。cargo-packager 为此提供了 [updater](https://docs.rs/cargo-packager-updater) 库。
