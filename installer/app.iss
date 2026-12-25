; Everything the installer knows about the app. Inno Setup reads this file, and so does build.rs for the window, which
; is why each line is a plain `#define Name "text"`.

#define AppName "led-setter"
; No AppVersion here: scripts\installer.ps1 passes the version of the workspace, and build.rs has it without that.
#ifndef AppIcon
  #define AppIcon "..\app\assets\icon.ico"
#endif
; The line under the name, and the publisher in the settings of Windows.
#define AppPublisher "led-setter"
; Never change it: a new one would install beside the old version. 1.0.0 and 1.1.0 have it too.
#define AppId "{E49F58C8-9759-4AE8-81D6-D6BA733A6670}"
#define AppExe "led-setter.exe"

; Where the program goes, and the two folders it writes to itself (crates/platform/src/paths.rs).
#define AppDir "{localappdata}\Programs\led-setter"
#define DataDir "{userappdata}\led-setter"
#define LocalDataDir "{localappdata}\led-setter"

; 1.0.0 and 1.1.0 have no argument that ends the running one. setup.iss asks the daemon as Windows does at log off.
#define QuitArgument ""
; The names the app uses: crates/platform/src/single_instance.rs and system_events.rs.
#define DaemonMutex "Local\led-setter"
#define DaemonWindow "led-setter-system-events"
#define GuiWindow "led-setter-gui-end-session"

; Up to two switches: the task in setup.iss, on or off at the first installation, its words. "" for none.
#define Switch1 "autostart | off | Start led-setter when I sign in"
#define Switch2 ""

; While the running app closes.
#define WaitText "It hands your keyboard back to its own lighting, then closes."
; After the installation.
#define DoneText "You'll find it in the Start menu."
; The two choices when it is removed.
#define KeepText "Your looks and settings stay, for when you install it again."
#define DeleteText "Your looks, settings, drivers and logs are deleted. This can't be undone."
