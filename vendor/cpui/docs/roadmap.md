# Roadmap

Platform support in CPUI 0.1.0 and the work planned after it. For the changes in each version,
see the [changelog](../CHANGELOG.md).

## Platforms

| Platform | Minimum version | Status |
|---|---|---|
| macOS | 13 | Verified |
| Windows | 10 | Verified |
| Linux | glibc 2.28 | Verified |
| iOS | 16 | Experimental; verified in the simulator |
| Android | 8 (API 26) | Experimental; verified in the emulator |

iOS and Android come with an Xcode project and a Gradle project for packaging an app; see
[Distribution](distribution.md).

## Version 0.1.0

The first release settles the public API. An application can be written from the documentation
alone: the guides in English and Chinese, a runnable example for every public type and method,
the [versioning policy](versioning.md) and the distribution guide.

## After 0.1.0

The items are listed in order of priority.

### Phones on devices

Running iOS and Android applications on real devices, so that both platforms leave the
experimental status.

### Extensions

These items are independent of each other and are scheduled as needed:

- mirroring the interface for right-to-left languages (shaping and bidirectional text are
  already supported);
- formatting numbers and dates by region;
- scrolling in both directions at once, and nested scroll areas that pass the scroll on to the
  outer area at their edges;
- a time picker, more image formats such as WebP, and more icons;
- multi-finger gestures;
- blur effects beyond shadows;
- an inspector laid over the window during development: layout bounds, widget identities, frame
  times, redrawn areas, and theme tokens that can be changed while running;
- margins, absolute positioning with anchors, and gradients;
- unstyled base widgets that provide only focus, keyboard and accessibility behavior;
- embedding GPU content such as video as a child layer;
- native integration as optional crates: system menus, tray icons, notifications, global
  shortcuts, single instance, deep links, and file pickers on phones;
- more widgets.
