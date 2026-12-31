# Flowers

> Sunflowers Behind Every Page

Render a configurable animated sunflower or a field background. Both are React Scalable Vector Graphics (SVG) components for browser hosts, using the same flower shapes and circular-stem geometry.

## Render a Flower

Import `FlowerSvg` from `@link-flowers/browser` and pass partial flower settings. The full flower moves in the wind and responds to the mouse, while head framing gives a static icon. Set a title for meaningful artwork, or omit it for a decorative image hidden from assistive technology.

```tsx
import { FlowerSvg } from "@link-flowers/browser";

export function Sunflower() {
  return <FlowerSvg
    title="Sunflower"
    flower={{ stem: { thickness: 9 }, petals: { innerWidth: 35 } }}
    settings={{ windStrength: 80 }}
    style={{ width: 300, height: 360 }}
  />;
}
```

## Render a Background

`FlowerBackground` fills the viewport by default and leaves foreground clicks alone. Its height is the large viewport (`100lvh`), so it never resizes as a phone browser shows or hides its toolbars. A field sized to the visible window redraws every flower on each frame of that animation, which jitters at the end of a momentum scroll on iOS. Mount it once in a persistent layout, beside the changing page content. Route changes keep the same SVG node, animation clock and wind phases. For an embedded example, set `fixed={false}` and supply a container height.

```tsx
import { FlowerBackground } from "@link-flowers/browser";

export function Background() {
  return <FlowerBackground settings={{ flowerCount: 36, flowerStrength: 40 }} />;
}
```

### Dark Mode and Clouds

`colorScheme="dark"` draws a black sky, layered gray clouds, and a dimmed field. Clouds use crisp SVG silhouettes in the same style as the hills. `colorScheme="system"` follows the device's appearance, including changes while the page is open. The default is `"system"`. Theme rules belong to each background and apply before hydration.

### Cloud Motion

Four clouds drift slowly to the right, wrapping only after their full outlines have left the viewport. Each cloud breathes slightly through SVG scale transforms. Cloud movement is independent of the pointer. A band of sky separates the lowest animated cloud from the highest hill, including small screens. The existing animation loop updates two transforms per cloud with cached nodes. Paths and React components stay intact. Panning fully up also stops updates to the offscreen flowers.

### Pan Up

`panUp` tilts the view from the field at `0` to the full sky at `100`. The field slides completely out of view while the clouds move lower and spread through the frame. The sky view fits their full vertical outlines and no longer reserves room for hills. The stars stay where they are, being far too distant to move with the camera. Intermediate values blend the compositions. Changes ease over 900 milliseconds. Pause and reduced motion make the change immediate.

```tsx
<FlowerBackground colorScheme="dark" panUp={100} />
```

### Field Size

A server can't know the window's size, so the scene's first drawing is hidden. Before revealing it, the scene measures itself and lays out its flowers at that size without transitions. No flower is ever seen stretched or jumping to a new place. `flowerCount` is the count for a field 1,280 pixels wide or wider. A narrower field holds fewer flowers, by the square root of its share of that width (`fieldCount`), so a phone's field holds 20 and stays full without crowding.

## Control the Background

A header menu lets a visitor change the background, and each choice persists per website. Its controls show only what can change the current view.

### Visibility and Motion Controls

`showFlowers`, `showClouds`, and `showStars` control the layers independently. Toggles fade over 240 milliseconds while their SVG nodes remain mounted. Hidden clouds, flowers, and stars stop their animation work. Disable all three for a static gradient. `paused` stops the flowers, drifting clouds, and live sky clock. Pause and reduced motion remove camera, color, and visibility transitions. The background's `onMotionChange` reports whether motion is running.

### Header Controls

Mount `BackgroundProvider` and `ManagedFlowerBackground` from `@link-flowers/browser/preferences` in a persistent layout. Put `BackgroundControls` from `@link-flowers/browser/controls` in the header. Appearance is the menu's single heading. Light, Dark, and System come first, then Play/Pause, Pause Below Top, Pan Up, Clouds, Gradient Only, and Hide Interface. Escape or a click outside closes the menu. The wordmark stays centered independently of the button, which aligns with the main card's right edge. Choices persist per website.

### Unavailable Controls

Controls that cannot affect the current view are disabled and show an SVG unavailable icon with a reason. Gradient Only disables motion, pan, and clouds until artwork is restored. A panned view whose flowers can return still allows Pan Down. Pan is disabled when only stars are shown, since they don't move. The device's reduced motion setting disables Play while retaining the static appearance controls.

### Hide the Interface

Wrap page content and navigation in `BackgroundInterface` from `@link-flowers/browser/preferences`. Keep the background, wordmark, and Appearance control outside those wrappers. Hide Interface fades the content and navigation away while retaining the page and scene. Hidden controls leave keyboard and assistive-technology navigation. The wordmark and Appearance stay visible. Toggle Hide Interface off or press Escape to restore the page. Focus returns to Appearance. Pause and reduced motion make the fade immediate. The hidden choice persists across reloads.

## Keep the Appearance

The page, the scene, and the browser's own colors follow one appearance. A saved choice applies before the first paint, so nothing flashes on a reload.

### Theme the Page

The provider sets the document's `data-theme` to `light` or `dark`, resolving the device's appearance when `colorScheme` is `system`. A host's foreground styles can follow the same appearance as the scene. Text and surfaces switch together to retain contrast. Scene colors and layer changes keep their animations.

### Saved Appearance

The browser's `local.link.background.v1` localStorage entry stores the color scheme, pan, cloud visibility, flower visibility, star visibility, interface visibility, explicit motion pause, Pause Below Top, and approximate IP coordinates. Gradient Only reflects the visible layers. Pan Up with clouds hidden is already a gradient when stars are unavailable or appearance is light. In dark appearance, available stars remain until Gradient Only hides them. The live date, time, and current scroll position are runtime state.

### Initial Appearance

Put `BackgroundBootstrap` from `@link-flowers/browser/bootstrap` in the document's head. It reads saved choices with the same parser as the provider and sets the document's appearance before paint. Add `suppressHydrationWarning` to the root HTML element for those attributes. The managed background shows a matching gradient until settings are restored and the scene is measured. The scene appears at the saved camera position without a loading pan. Later changes retain their normal transitions.

#### Browser Colors

Bootstrap owns one native `theme-color` meta element across hydration and
navigation. It and the page canvas follow the resolved appearance: blue
in Light and black in Dark, including System and saved overrides.

## Show Real Stars

Dark appearance can draw the night sky a visitor would see from their approximate place and time. The map comes from a public star catalogue, and it never asks for a device's location.

### Real Stars

Supply `observer={{ latitude, longitude }}` and optionally `time` as Unix milliseconds. The managed background asks the host's `locate` callback for approximate IP coordinates automatically after saved settings load. The callback can return no location when the host lacks metadata. Saved IP coordinates are reused. Without an observer, no star map is invented. The live background follows the device's current date and time. It never calls the browser's Geolocation API or requests GPS permission. Hosts can pass an explicit `time` to draw a particular instant.

### Star Visibility

Stars appear in dark appearance when approximate IP coordinates are available. Availability has no menu button or failure message. Gradient Only hides the stars with the other artwork. Returning to the scene reuses the available coordinates. The component's `showStars` prop still controls star visibility for embedded artwork.

### Website Location

The websites use `SiteBackgroundProvider` from `@link-web/site/background-provider`. Their `/api/background/location` route reads Vercel's IP coordinate headers and rounds them to one decimal place. The response is private and never cached. No extra location service receives the IP address. Missing metadata returns HTTP 204 with no body. The scene omits stars silently. Unexpected request failures are logged without a page message. The websites prohibit device location with `geolocation=()` in Permissions-Policy.

### Star Coordinates

The catalogue retains 2,871 stars through magnitude 5.5 from the CC0 Open Source Bright Star Catalog. The drawn map uses the 927 stars at magnitude 4.5 or brighter. Fainter stars are omitted before projection. ICRS coordinates advance from J1991.25 proper motions, then precess from J2000 axes to the date's equator. Local sidereal time turns them into the observer's visible sky. Location, hour, and season all affect the map. Stars below the horizon are omitted. The view faces north, centered 30 degrees above the horizon.

### Catalogue Source

The publisher's [Star Catalog repository](https://github.com/johanley/star-catalog) releases the catalogue under [CC0 1.0 Universal](https://github.com/johanley/star-catalog/blob/accdf3470be13e468397a80eca2bae75553eac2f/LICENSE.txt). The source is pinned at commit `accdf3470be13e468397a80eca2bae75553eac2f`; its data blob is `417c56885799974ecabf133c02a52b241f7ed14b`. Only numeric positions, proper motions, magnitudes, and HIP identifiers are included. No application code or additional repository license is imported.

### Map Limits

The map omits atmospheric refraction, planets, and the Moon. Dark appearance displays a star chart even during daylight. The camera shows part of the sky, so an above-horizon constellation can remain outside the frame. Pan Up leaves the chart in place. Portrait view crops more of the sides than landscape view. Supported dates run from 1900 to 2100.

## Draw a Flower on a Server

`HeadArt` from `@link-flowers/browser/art` draws one sunflower's head as
a whole SVG, with no state, effects or animation. A server renders it
once, as a website's share card does. Its petals are the same shapes
`FlowerSvg` draws. Every element inside the SVG is plain SVG, since an
image renderer such as Next's `ImageResponse` accepts nothing else there.

```tsx
import { HeadArt } from "@link-flowers/browser/art";

export function Sunflower() {
  return <HeadArt size={189} />;
}
```

### Field Size

A server can't know the window's size, so the scene's first drawing is hidden. Before revealing it, the scene measures itself and lays out its flowers at that size without transitions. No flower is ever seen stretched or jumping to a new place. `flowerCount` is the count for a field 1,280 pixels wide or wider. A narrower field holds fewer flowers, by the square root of its share of that width (`fieldCount`), so a phone's field holds 20 and stays full without crowding.

## Configure the Components

Both components take `flower`, `settings`, `paused`, `interactive`, `pointerTarget`, `className`, `style`, `title`, and `onMotionChange`. `FlowerSvg` also accepts `framing="head"` or `framing="full"`. `FlowerBackground` accepts `fixed`, `pauseBelowTop`, `colorScheme`, `panUp`, `showFlowers`, `showClouds`, `showStars`, `observer`, and `time`. Fixed backgrounds observe the document's pointer by default. `pointerTarget` selects another container. Mouse, pen, and the primary finger bend flowers. Lifting or cancelling the finger releases them. Passive listeners preserve native scrolling.

### Flower Settings

`FlowerOptions` accepts partial groups for petals, center, stem, leaves and canvas framing. Settings include colors, petal arrangement and dimensions, stem length/radius/sweep, individual leaves and transparent framing. The [typed definition and defaults](../../../../../shared/settings.ts) own the complete field list. Invalid dimensions, nonfinite numbers and invalid colors are refused before rendering.

### Scene Settings

`SceneSettings` owns count, bloom and leaf size, size variance, stem width, leaf angle variance, wind strength and speed, packing, overlap, field and hill position, sky clearance, mouse push and reach, easing, and seed. All are optional props with shared defaults. Defaults preserve 36 flowers, 30px sky clearance, 40px flower push, 400px reach, 340ms easing, 35% packing, and 0px hill drop. The seed keeps placements stable across renders.

## Motion and Lifecycle

The stem stays anchored at its root, and the head center and leaves follow the same circular arc. The head inherits the stem tangent without independent roll. One controller updates SVG attributes per scene without React renders on each frame. Layout is solved at construction or resize. Pause, reduced motion, document visibility and offscreen detection stop frame work. Unmount removes listeners and observers. Resuming keeps elapsed animation time without a jump.

### Pause Below Top

Pause Below Top is on by default for fixed backgrounds. Motion eases to rest over 500 milliseconds whenever the page is below scroll position zero, and resumes smoothly only at the top. Scrolling upward while still below the top keeps the scene still for reading. The page is the window or an element at least half the window's height, such as an app's scrolling view. Smaller scrolling boxes do not change background motion. Turn Pause Below Top off to allow motion at any scroll position.

### Manual Pause

Manual Play/Pause stores a separate choice: Play respects the reading pause, and Pause keeps motion stopped everywhere. The button always reflects that manual choice. Device reduced motion, hidden documents and offscreen scenes stop frame work immediately without resetting the pose.

## Browser Support

The components require browser SVG, requestAnimationFrame, ResizeObserver, IntersectionObserver and media-query events. They prerender without browser globals, then animate after mounting. A native host imports `@link-flowers/shared` alone, never the DOM artwork. Rendering cost includes changing SVG paths and paint, so callback timings from a software browser do not establish GPU or mobile performance. The [design choices](decisions.md) explain these boundaries.

<!-- docs-tree:start -->

## Docs

- [Decisions](decisions.md): Why flower rendering and animation share one browser implementation

<!-- docs-tree:end -->
