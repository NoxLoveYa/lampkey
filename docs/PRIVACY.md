# Privacy

What Lampkey asks of the network, and what it reads from your keyboard. The short version is in the [README](../README.md#privacy).

## What goes online

The app goes online for these requests only:

- **Switch list:** when you open the switch picker, the list is fetched at most once per run, and only if the saved copy is more than a day old.
- **Shared presets:** only after you say yes to it, once. Then the list is fetched when you open Presets and the saved copy is more than an hour old, and a preset when you open or use it. You can change the answer in Settings.
- **SDK catalog:** the window checks it on GitHub at most once a day while it is open.
- **SDK download:** from the vendor's download host, only after you press Install.
- **New versions of Lampkey:** the window looks on GitHub at most once a day while it is open, unless you turn "Look for updates" off. A new version is downloaded and installed only after you confirm.
- **Bug reports:** only after you press Report, or Report and go back.

All of them go to GitHub, except the SDK download when the vendor hosts it elsewhere, and a bug report, which goes through a small server of the project ([reports/](../reports/README.md)). **Share** opens a form of GitHub in your browser; the app itself sends nothing.

## Bug reports

"Report a bug" and "Go back" send your words, the versions of Lampkey and Windows and the keyboard's model. They become a public issue on GitHub, without your name. You need no account. A version of Lampkey that has no address to send them to opens the form for a bug in your browser instead, filled in, and you post it there. Without a connection the report waits on this PC for up to 7 days and is sent when you open Lampkey again.

## Key presses

Reactive effects, the lights for Caps Lock and locked keys, the sleep mode and the live picture in Lampkey's window read key presses while they are on. The keys are processed on this PC. They are not logged, saved or sent anywhere.

## The Fn layer

The light for the Fn layer reads that Fn is held, and asks the keyboard what its Fn layer holds. Nothing of it is saved or sent anywhere. It needs a Wooting whose firmware reports keys, and only one of its model connected.

## Profile changes

The light for profile changes reads that a key which switches the keyboard's profile was let go, not which key it was, and then asks the keyboard about its active profile. It also asks when the keyboard is plugged in or the PC comes back, and it does all this with no window open too. Nothing of it is saved or sent anywhere. It needs a Wooting whose firmware reports keys, and only one of its model connected. A profile switched in Wootility does not blink. While the light is switched off ("Light on" in the tray), no key blinks and nothing is read or asked for it.

## Key labels

While Lampkey's window shows the picture of a Wooting, it reads from the keyboard what its keys are set to in the active profile, to label them. The labels are shown in that window only and are not saved or sent anywhere. The text of a key that types text is never shown.

## The active profile and its brightness

The active profile's name and settings are read while the window shows the keyboard. They are shown in that window only and are not saved or sent anywhere. A Wooting dims whatever a program sends by the brightness saved in its profile (Wootility turns it down with Tachyon mode). While the light is on, a bulb next to the keyboard's name says when that leaves less than the full light, and how much; raise it in Wootility. The keyboard drawn in the window stays at full light.
