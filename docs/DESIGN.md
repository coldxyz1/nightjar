# Nightjar after dusk

The record sets the light. Indigo glass picks up two colours from the current cover, with a bright accent for the active page, transport, song and lyrics. A personal hue can take over. Soft blue curtains sit behind the library, with warmer pools of amber and rose in the listening room. The bright pink heart always means a saved song.

**Flight path** is the thread through the app. A folded bird follows the progress of a song across a ribbon of light. Small reflections travel along the same curves. With live radio there is no end point, so the turntable arm stays at the outer groove. The spectrum appears only with a readable audio source.

Instrument Sans keeps titles and controls clear at small sizes. Fraunces italic carries the personal moments in the annual diary, prints and full-screen lyrics. The current word lights up along its actual letters. Word pop lifts its shaped glyphs, karaoke fills from left to right, and slide eases the line into place.

## Around the player

Home opens with the playing record, recent songs and playlist covers. Below them, Nightbook leads into albums and a pair of playable charts. The library scrolls separately, with the player in its own strip. On narrow windows the charts stack, the library folds to icons and arrows move between groups of player looks.

**Nightbook** uses listening history on this computer. The overview pairs a stack of favourites with total minutes, plays, songs and artists. Two charts show when the music played. The next chapters feature the top song and artist, with their rankings. Arrows step through years that have entries. The first visit without history offers a way back to music.

Open the player from the dock to return to the last look. The microphone goes to lyrics and the Home sleeve opens vinyl. The full-screen scene name opens a picker. Up and Down step through scenes, and Escape closes the picker before leaving full screen.

| Demo selector | View |
| --- | --- |
| `year` | Nightbook |
| `settings:6` | Appearance with live preview, cover or custom hue, solid panels, reduced motion and four lyric styles |
| `settings:5`, `updated` | About and the update-ready example |
| `look:0` to `look:7` | Lyrics, Vinyl, Cassette, CD, Halo, Cover, Stack, Print |
| `stage:0` to `stage:3` | Night flight, Turntable, Verse, Record shelf |
| `stage:4` to `stage:7` | Night clock, Artwork, Sleeve notes, Broadside |
| `stage:8` to `stage:11` | Spotlight, Echo tunnel, Orbit, Messages |
| `stage:12` to `stage:15` | Last light, Postcard, Constellation, Split screen |

## Motion and rendering

Short gestures take 120–270 ms. A damped spring follows the current line. The cover travels between the player and cinema using positions relative to each window size. The monitor sets the pace of active motion. Reduced motion snaps between states, stops decorative movement and keeps the current sung word readable.

The background grid, grooves and broad light fields stay fixed during playback. Cinema moves small lights over them. The label turns separately. This preserves reuse of static pixels in the current renderer. The cover cache serves the generated artwork and textures. The window icon and in-app mark use the same transparent master.

## Artwork

Seven original pictures generated with the built-in image generator live in [assets/pictures](assets/pictures/). The 512 px exports total about 226 KiB. Each is under 60 KB. The icon is a transparent PNG and the rest are WebP. The rest of the demo library keeps its hand-coded prints.

<details>
<summary>Generation prompts by exported file</summary>

**icon.png**

One original finished Windows app icon for a nightjar bird music player. Square, transparent outside the icon. Bold beautifully streamlined nightjar bird flying up toward the right, two long asymmetrical scythe-shaped wings swept dramatically up and back to the left, swift silhouette with a small head, a fine beak pointing right and elegant fan tail. Large folded pearlescent facets of ice white, lavender, cyan and pastel peach, deep indigo cutouts in the wings. Center it on a rich midnight blue to electric violet rounded-square squircle tile with a soft dimensional glass rim, tiny glint at upper left, highlights restrained. Tile nearly fills canvas with fully transparent exterior corners and minimal 2% margin. Bird is unmistakable, bright and simple, fills 80% of tile, reads perfectly at tiny 24 pixels. Polished, crisp near-vector edges. Absolutely no type, no letters, no environment, no circles, no rings, no musical note, no watermark, no checkerboard, no cast shadow outside tile.

**curtain.webp**

Square full-bleed atmospheric light-field texture for a music player. Wide sweeping translucent curtains of deep blue, saturated sapphire and blue-violet aurora, shot as if from inside the aurora. Gentle long strands of vertical light with shifting edges, brighter flowing arcing diagonal band going from bottom left to upper right, ink black to ultramarine recesses and a few luminous cyan and magenta edges. Soft long exposure, dreamy dark rich saturated colour. No landscape, stars, sun, ground, horizon, texture letters, graphic elements, people or words. Abstract, beautifully smooth, borderless, 1:1.

**embers.webp**

Square borderless fine art texture of defocused distant lights through dark smoked glass. Sparse bokeh circles of different diameters, violet, amber, crimson, indigo and electric pink lights floating against midnight purple-black. Soft flaring burnt-orange light leak along the far left edge and some subtle vertical streaks. Photographed on spherical film lens in soft focus. Deep dark empty middle, rich glow across outer thirds, layered real lens texture, cinematic night. No text, borders, brand or recognizable objects. 1:1.

**tide.webp**

Original illustrated record sleeve, perfectly square edge to edge, no text whatsoever. A heroic, graphic, tall red-and-cream striped lighthouse on a rocky jetty slightly right of center, throwing two long pale peach triangular beams through incredible turquoise mist. Monumental crashing dark blue and electric teal waves with flecks of ivory sea foam in foreground, dusky vermilion apricot sky, tiny distant gulls. Dramatic scale, magical orange window, three-quarter angle. Midcentury travel poster meets a fresh tactile gouache and Japanese woodcut print, visible mottled paper, limited palette with strong toasted coral and petrol teal, bold cut-paper shapes that read in miniature. No lettering, no typography, logos, frames, or people.

**bus.webp**

A square original beautifully illustrated indie music album cover with no type at all, grainy silkscreen editorial illustration. The back of a lone bright persimmon-red vintage city bus driving away along a curving hilly freeway in the electric blue night, glowing windows and buttery red reflections on wet asphalt, lush midnight silhouettes of trees, lavender apartment skyline with lit windows and a slender ivory crescent moon. The bus is the large strong focal point. Sapphire cobalt and sharp red contrast. Graphic cinematic bold shapes, elegant limited palette, atmospheric grain, fine irregular ink texture. Full bleed edge to edge. No borders, no type, no characters, no readable signs, numbers, logos or brands.

**hush.webp**

An original square illustration of floating iridescent wired over-ear headphones resting in a crescent of lavender moonlit clouds, one little four point sparkle, rich midnight navy empty background with subtle halo. Centered still life vignette, gentle editorial gouache and smooth grain, a solitary ethereal object with ice blue and orchid highlights, one thin pink headphone cord trailing off into a curl. Lots of dark navy negative space all around smoothly fading into solid midnight, art for a no music empty state. Nothing written, no people, no logos, no symbols or signs, no watermark, no visual frame or badge.

**paper.webp**

Square full bleed high quality macro photograph of unprinted warm off-white thick recycled cotton rag paper with a visible fine fibrous mottled texture. Softly lit from left, natural subtle flecks. Flat unbroken sheet fills entire frame, no edges or corners. Texture asset for a tactile music player paper sleeve. No text, no marks, no branding, no graphic, no objects. 1:1.

</details>
