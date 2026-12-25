; Everything the installer knows about the app. Inno Setup reads this file, and so does build.rs for the window, which
; is why each line is a plain `#define Name "text"`.

#define AppName "Lampkey"
; No AppVersion here: scripts\installer.ps1 passes the version of the workspace, and build.rs has it without that.
#ifndef AppIcon
  #define AppIcon "..\app\assets\icon.ico"
#endif
; The line under the name, and the publisher in the settings of Windows.
#define AppPublisher "NoxLoveYa"
; Never change it: a new one would install beside the old version. 1.0.0 and 1.1.0 have it too.
#define AppId "{E49F58C8-9759-4AE8-81D6-D6BA733A6670}"
#define AppExe "lampkey.exe"
; The old name of the app, up to 1.1.0. An update brings its autostart entry, shortcut and exe along. Its data folders
; keep the name and stay in use.
#define OldName "led-setter"
#define OldAppExe "led-setter.exe"
#define OldDataDir "{userappdata}\led-setter"
#define OldLocalDataDir "{localappdata}\led-setter"

; Where the program goes, and the two folders it writes to itself (crates/platform/src/paths.rs).
#define AppDir "{localappdata}\Programs\Lampkey"
#define DataDir "{userappdata}\lampkey"
#define LocalDataDir "{localappdata}\lampkey"

; 1.0.0 and 1.1.0 have no argument that ends the running one. setup.iss asks the daemon as Windows does at log off.
#define QuitArgument ""
; The names the app uses: crates/platform/src/single_instance.rs and system_events.rs. They keep the old name on purpose,
; so that an old and a new version never drive the keyboard together, and setup finds either.
#define DaemonMutex "Local\led-setter"
#define DaemonWindow "led-setter-system-events"
#define GuiWindow "led-setter-gui-end-session"

; Up to two switches: the task in setup.iss, on or off at the first installation, its words. "" for none.
#define Switch1 "autostart | off | Start Lampkey when I sign in"
#define Switch2 ""

; While the running app closes.
#define WaitText "It hands your keyboard back to its own lighting, then closes."
; After the installation.
#define DoneText "You'll find it in the Start menu."
; The two choices when it is removed.
#define KeepText "Your looks and settings stay, for when you install it again."
#define DeleteText "Your looks, settings, drivers and logs are deleted. This can't be undone."
