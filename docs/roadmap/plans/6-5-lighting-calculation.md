# Plan 6.5: Lighting calculation from floor plans, as an area of its own

Roadmap item [6.5](../phase-6-beyond.md#6-5) (size XL, needs 2.5), issue #278. Design:
[ADR 0004](../../adr/0004-incremental-analysis.md) (jobs, results never stored),
[queries.md](../../architecture/queries.md#future-capabilities) (jobs, GPU compute, results cache),
[architecture.md](../../architecture.md) ("Where a new feature goes"). Cited code is `master` at `c4ec35f5e`, read and
not run. **Assumption** marks what was not verified.

## Goal and done-when

The luminaires already placed in the rooms of a project give a lux map on the working plane, from the manufacturer's
LDT or IES file of each part, in a workspace of its own: **Lighting**, beside Schematic, Panel layout and Simulation.
It is a planning aid ("where do the lamps go, are there enough"), not a proof for a standard; the report says so.

The work is **one pull request with one commit per step** ([decided](#decided-2026-12-06)): 19 commits in three
stages. Stage 1 is artificial light in empty rooms, stage 2 furniture, glare, emergency lighting and the daylight
factor, stage 3 sun, skies, a year of weather, glare from windows and blinds.

1. **Roadmap done-when:** a sample floor plan yields illuminance values within tolerance of a reference calculation,
   as a cancellable job.
2. **Area:** the Lighting workspace opens with its ribbon tab, its view and its panes, shows the lux map of a level
   and updates it after a luminaire moves, without a step by the user.
3. **Everywhere:** the calculations, their report, their checks and their exports are entries of a built-in plugin
   `lighting`, so the editor, the command line and the MCP server offer them.
4. **Both questions of the issue:** a basic calculation inside OpenECraft, and a hand-over of rooms and luminaire
   positions to DIALux and Relux without placing everything again.
5. **Furniture:** a desk, a shelf or a cabinet in a room throws its shadow on the map and takes part in the
   reflected light; a task area on a desk has its own values and requirement.
6. **Glare:** every room has a UGR value for the worst seat and direction, compared with the limit of its use.
7. **Emergency lighting:** escape routes and open areas show their illuminance and uniformity with the emergency
   luminaires alone, and a check tells where a route is too dark.
8. **Daylight factor:** windows and roof windows give a daylight-factor map of each room, and the map of artificial
   light can be shown together with daylight at a given brightness outside.
9. **Sun and skies:** for a date, a time and a sky (clear, intermediate, overcast) the view shows the daylight in
   lux with the patches of sunlight, and how many hours of sun a room gets on a day.
10. **A year of weather:** from a weather file the results say for which share of the hours of use daylight alone
    is enough, at every point and per room.
11. **Glare from windows:** every seat has a daylight glare probability for a moment, and the share of the hours
    of use in which it disturbs.
12. **Blinds:** a blind on a window, lowered by hand or by a rule, changes daylight, sun patches and glare, at a
    moment and over the year.

Not in 6.5: mirror-like reflections (glossy desks, glass façades opposite), fixed shading parts of a façade
(overhangs, fins), light control that follows daylight and its energy, exterior lighting, light through open doors
into the next room, the supply of the emergency luminaires (batteries, central systems). See [Later](#later).

## Current state

- **Rooms exist.** A room is an `Enclosure` of `EnclosureKind::Room` in `Project.layout` (`model/panel.rs`): name,
  inside ceiling `height`, `outline` (inside faces of the walls, mm, right angles only), `inner_walls`, `level`,
  `items`. Buildings have levels with `elevation` and `height`. Walls are derived from the outline
  (`panel/rooms.rs`), have no thickness and are not shared by two rooms; roofs cut ceilings (`panel/roofs.rs`).
  A room has no use, no reflectances, no working plane.
- **Luminaires exist.** A placed one is a `PanelItem` of the room with `part`, `tag`, position on a `face` and a
  `rotation` in steps of 90°. `installation::Kind::Light` classifies the part, `installation::placed` gives its plant
  position, height above the floor and ceiling. No suspension length, no free aiming.
- **Windows exist, as holes.** A window is a `PanelItem` with `Opening::Window` on a wall face (sill and size from
  the item); a `RoofWindow` has a size and a part. Neither has glazing data or a blind.
- **The place exists, the time does not.** The plot's `GeoReference` has `north` and, if known, latitude and
  longitude (`set_reference_point`). There is no time zone and no weather data.
- **No furniture.** A room holds devices, openings and the cabinets that stand in it; there is no desk, shelf or
  partition, and no area of a task.
- **Emergency lighting is a symbol.** `inst_emergency` and parts whose subgroup says "emergency"
  (`installation::default_plan_symbol`); no escape route, no flux in emergency operation.
- **The plan exists.** `PageKind::InstallationPlan(level)` is drawn from the rooms through `render::Draw`
  (`render/installation_plan.rs`); `page_map` converts plant and page coordinates.
- **No photometry.** No LDT, IES, candela or lux anywhere. Parts carry `Luminous flux: N lm` as text in `tech_data`
  (bundled Ledvance and Signify catalogs); `GEN.LAMP-*` only in the description. A part's 3D model is parsed at
  import and embedded (`Part.model_3d: Option<Shared<Mesh3d>>`); `AttachmentKind` has no photometric kind.
- **Jobs exist.** `openecraft-jobs` (`Runner`, `Ctx`, `Handle`, `Slots`) is used by the session for the analysis,
  the checks and the report tables (`Session::report`: one slot per result, the earlier result shown while the new
  one is computed) and by the editor for exports and the 3D scene. Nothing in production calls `Ctx::partial` yet.
  The browser has no worker threads until [1.6](../phase-1-speed.md#1-6): a job runs at once on the UI thread.
  The progress files still list 2.5 as upcoming although its local part is in the code.
- **A heat map exists, the wrong way.** `panel/thermal.rs` `HeatMap` is drawn with the egui painter in
  `panel_ui.rs`, each frame, with alpha, and is not exported. `render::Draw` has filled polygons in RGB
  (`Ink::Color`), lines, texts and rectangles on the canvas, in SVG and in PDF, but no transparency and no colour
  images.
- **A workspace is a known shape.** The circuit simulation (#394) is the template: `Workspace`, default dock tree,
  context ribbon tab, commands, tool panes, `app/simulation_ui.rs`, plugin `builtin/simulation.rs`, tools of the
  command line, `docs/features/simulation.md` in four languages.
- **Exports.** The IFC export writes enclosures as distribution boards: no storeys, no `IfcSpace`, no light
  fixtures. There is no export of rooms.
- **Examples.** None has ceiling luminaires in a room; the `.epr` import brings rooms with generic ceiling lights.

## Target

### The area

| Piece | What |
| --- | --- |
| Workspace | `Workspace::Lighting`, key `lighting`, title "Lighting"; command `workspace_lighting` in the Tools tab |
| Centre | A view of its own, `Pane::LightingView` ([decided](#decided-2026-12-06)): the rooms of a level in plant coordinates with the map, levels one at a time or side by side, in 2D and in 3D with the colours on the surfaces |
| Ribbon | Context tab "Lighting", key tip `U` (`L` is the layout space): Calculate / Stop, scene with date, time and sky, what the map shows, Arrange, add (furniture, task area, seat, escape route, blind), level, 2D / 3D, display (colours, isolines, values), panes, report, export |
| Right pane | `ToolPane::Lighting`: the data of what is picked: room, luminaire (with its light distribution as a polar diagram), window with glazing and blind, furniture, task area, seat, escape route |
| Bottom pane | `ToolPane::LightingResults`: one row per room, task area, seat and escape route: required and reached values, state; a click shows it |
| Year pane | `ToolPane::LightingYear` (stage 3): the year of a room or point as days by hours, the place, the weather file and the hours of use |
| Status bar | Progress and Cancel of the running calculation (as the exports) |

The view is `LightingUi` in `crates/openecraft-canvas/src/lighting_ui.rs`, as the layout space is `PanelUi`: the
editor draws it in the centre (`dock_ui.rs` `pane_content`), the website can show it later. It is the main document
of the workspace and is shown by one command, `lighting_view`. The three panes get a section "Lighting" of their
own in View › Panes ("Tools" holds 10 of its 12).

- **2D:** the rooms are drawn by the room drawing of `render/installation_plan.rs` through `render::Draw`
  (`EguiDraw`), without a page: walls, openings, plan symbols of the luminaires (**Assumption**: that drawing can
  be called without a page; if not, commit 5 splits it out). Under them the map: bands, isolines, values, legend,
  drawn through `Draw` too, so the report prints the same picture. `Draw` has no transparency, hence under, not
  over.
- **Working in it:** pan and zoom, pick a room, pick and move a luminaire (typed ops, the map follows), the value
  under the pointer, the room's numbers beside its name. From stage 2: draw and move furniture, task areas, seats
  and escape routes the same way. From stage 3: a slider for the time of day moves the patches of sunlight.
- **3D:** the rooms with the illuminance of floor, walls and ceiling as colours, which the radiosity gives without
  more calculation, on the scene and camera of the layout space (**Assumption**: `panel_ui`'s `scene3d` and `gpu3d`
  can be used from a second view; commit 7 finds out first).
- **Not a page:** the installation-plan pages stay as they are; the map on a printed plan is the lighting report.

The panes and the view take the `Session` and their own state, not `App` (`panes_on_app.txt`); writes go through
typed ops.

### Scenes and what the map shows

A scene says which light is on; the view shows one scene at a time, and results are kept per room and scene.

| Scene | Light | Calculated |
| --- | --- | --- |
| Normal | all luminaires, maintained | direct and reflected |
| Emergency | emergency luminaires at their emergency flux | direct only, on the floor |
| Daylight factor | overcast sky through windows and roof windows | direct from the sky and reflected, in percent of outside |
| Normal with daylight | both, at a typed illuminance outside | sum of the two maps |
| Daylight at a moment | sun and sky for a date, a time and a sky (clear, intermediate, overcast, or the hour of the weather file), blinds as set | direct from sun and sky and reflected, in lux |
| Year | every hour of the weather file, blinds by their rule | values per hour, summed up to shares of the hours of use |

The map shows illuminance (lx), daylight factor (%), daylight autonomy (% of the hours of use), hours of sun, or
glare at the seats (UGR for luminaires, daylight glare probability for windows). Values are calculated on the
working plane of the room, on task areas, on the floor (emergency), along escape routes and at seats.

### Data

- **Photometry on the part:** `openecraft_parts::photometry` (serde only): `Photometry` (C planes, gamma angles,
  cd/klm, symmetry, lamp flux, light output ratio, luminous area, power), readers for EULUMDAT (`.ldt`) and IESNA
  LM-63 (`.ies`), interpolation `intensity(c, gamma)`, flux by integration. `Part.photometry:
  Option<Shared<Photometry>>`, parsed at import and embedded like `model_3d`, so it travels with the project and
  the parts server. `AttachmentKind::Photometry` keeps the manufacturer's file on the server.
- **Without a file:** a luminaire with only `Luminous flux` is calculated with a diffuse distribution, its room is
  marked "estimated" and a check says which parts lack a file. The bundled catalogs work from the first day.
- **Room:** `Enclosure.lighting: RoomLighting` (`skip_serializing_if` default, as `climate`): use (a row of the
  requirements table), required lx and uniformity (from the use or typed), working plane (750 mm), wall zone
  (500 mm), reflectances of ceiling, walls and floor (0.7 / 0.5 / 0.2), maintenance factor (0.8), grid (automatic).
- **Luminaire:** `PanelItem.drop` (suspension below the ceiling, mm). The C0 plane follows `rotation`.
- **Requirements:** a table of uses as data rows with `tr_const!` names: required lx, uniformity, UGR limit,
  daylight factor, hours of use ([decision 2](#decisions-for-the-maintainer)); a file once rule sets are data
  ([6.3](../phase-6-beyond.md#6-3)).
- **Furniture (stage 2):** `Enclosure.obstructions`: boxes with a name, place, turn, size, height of the lower edge
  and reflectance (desk, shelf, partition, machine), with a few presets. The cabinets that stand in a room count
  without being drawn again (**Assumption**: their place in the room is in the model as the 3D view draws it).
- **Task areas (stage 2):** `Enclosure.task_areas`: rectangles at a height with a use of their own, calculated with
  a band of 500 mm around them; the room's working plane stays the background.
- **Seats (stage 2):** `Enclosure.observers`: place, eye height (1,200 mm seated, 1,700 mm standing) and direction
  of view. Without any, seats are assumed on a grid, looking along both axes of the room in both directions.
- **Emergency (stage 2):** `Level.escape_routes` (a line of points through rooms and doors, a width),
  `RoomLighting.open_area` (a room people cross without a marked route), a task area marked as high risk. The flux
  of a luminaire in emergency operation is the part's `Emergency luminous flux` or a share of its flux; a placed
  luminaire can override it.
- **Windows (stage 2):** light transmittance and frame share on window openings and `RoofWindow`s, from the part
  if it states them, else defaults (0.7 and 0.3), and a dirt factor per room.
- **Place and time (stage 3):** latitude, longitude and north of the plot's `GeoReference` as they are, a time
  zone beside them, the reflectance of the ground outside (0.2). Without a place, the scenes with sun say so
  instead of guessing.
- **Weather (stage 3):** `Layout.weather`: place, time zone and, per hour of a year, the direct and the diffuse
  radiation, read from an EPW file the user picks and kept reduced as a document of the project (**Assumption**:
  stored as the pictures of floor plans are). No weather file ships with the program.
- **Blinds (stage 3):** a window or roof window has a `shade`: a fabric (transmittance, openness) or slats (width,
  spacing, angle, reflectance), how far it is lowered, and its rule for the year (stays as set, or lowered while
  the sun reaches the room). Presets for common ones.
- **Results** are never stored in the project: the session keeps them per room and scene with the hash of their
  inputs; the cache on disk is [2.11](../phase-2-object-model.md#2-11). The year of daylight does not depend on the
  luminaires, so moving a luminaire does not start it again.

### Engine

`openecraft-core/src/lighting/` (feature layer, an entry in `CORE_RULES`; may use `geom`, `parallel`, `issue`,
`table`, `model`, `panel`, `installation`, `parts`; not `analysis`, `render`, `svg`):

- `scene`: one room as surfaces (floor, ceiling, walls from the outline, inner walls as occluders, windows dark),
  luminaires with position, direction and photometry. The only reader of the room model, so
  [6.20](../phase-6-beyond.md#6-20) (walls as objects) changes this file alone.
- `grid`: points on the working plane inside the outline less the wall zone.
- `direct`: point by point, `E = I(C, gamma) * cos / d²`; a luminaire nearer than five times its luminous size is
  split into parts; the line of sight is tested against inner walls and re-entrant corners.
- `indirect`: radiosity by progressive refinement over patches of the surfaces. Every round is a usable result, so
  it reports partial results and stops between rounds; a fixed order and `f64` make native and WASM equal
  ([ADR 0004](../../adr/0004-incremental-analysis.md)).
- `result`: values in lx, maintained average, minimum, maximum, uniformity, power per area, share of direct light.
- `isolines`: bands and contour lines for the drawing. `estimate`: how many luminaires a room needs, and a
  regular field of them.

Stage 2:

- `visibility`: one test "does A see B" for every part of the engine, against inner walls, corners and
  furniture, with a grid over the room so that many boxes cost little. Furniture also becomes patches of the
  radiosity: it shades and reflects.
- `glare`: UGR by the formula of CIE 117 for a seat and a direction: the luminance of each luminaire towards the
  eye from its intensity and its luminous area seen from there, its solid angle, the position index, and the
  background luminance from the reflected light at the eye. The room's value is the worst seat and direction.
  Outside the range the formula is made for (very small or very large luminous areas, indirect luminaires,
  luminaires without a light distribution) the result says "not rated" instead of a number.
- `emergency`: the Emergency scene: direct light only, as the usual rule for emergency lighting, on the floor;
  along an escape route the points of its centre line and of its middle band, in an open area the floor less a
  border; minimum and the ratio of largest to smallest value. A route is calculated room by room; light through
  doors does not count. A check on places: an emergency luminaire near every exit door and bend of a route.
- `daylight`: the sky as a dome of patches, each with a luminance; a window is an opening the sky is seen
  through, less transmittance, frame and dirt. Sky light that reaches the grid is the direct part; sky light that
  reaches walls, floor and furniture goes into `indirect`, which is reused unchanged. With the CIE overcast sky
  the result is the daylight factor: inside over outside under the open sky; it needs no north and no place.
  Outside, the other buildings of the plot and the roof of the own building hide the sky and reflect a little
  (**Assumption**: their outer shape can be taken from rooms, levels and roofs as the 3D view draws them).

Stage 3:

- `sun`: where the sun stands for a place, a date and a time, from the usual closed formulas; sunrise and sunset.
- `sky`: the luminance of every patch of the dome for the standard skies of the CIE (clear, intermediate,
  overcast) and, for an hour of weather, by the Perez all-weather model from the direct and the diffuse radiation,
  with its luminous efficacy to get from radiation to light ([decision 12](#decisions-for-the-maintainer)).
- The sun in `daylight`: a beam through the windows, with the glass passing less at flat angles; where it lands is
  a patch of sunlight, which then lights the room through `indirect`. Hours of sun of a point on a day are the
  times its line to the sun is free.
- `shade`: what a blind does to light: a fabric passes a share straight through its openings and scatters the
  rest; slats pass the sun only below their cut-off angle and send the rest up to the ceiling and down into the
  room in shares that follow from their geometry and reflectance. A window behind a blind becomes a dimmer,
  scattering source.
- `year`: daylight coefficients: the reflected light is solved once with one channel per patch of the sky, so the
  costly part, visibility, is done once and every hour is a multiplication. The sun of each hour is added
  directly. A second set of coefficients with the blinds lowered serves the hours the rule lowers them; all
  blinds of a room move together ([decision 14](#decisions-for-the-maintainer)). Results: per point and room the
  share of the hours of use above the required illuminance (daylight autonomy), the shares too dark, useful and
  too bright, the hours with direct sun, and the median illuminance outside, which replaces the typed one of the
  daylight-factor target.
- `window_glare`: daylight glare probability at a seat: the illuminance at the eye and, as glare sources, every
  piece of sky seen through a window and the sun itself, each with its luminance, solid angle and position
  index; classes from imperceptible to intolerable. Over the year the simple form from the illuminance at the
  eye, with every hour the sun is seen counted as glare ([decision 15](#decisions-for-the-maintainer)). From a
  model of diffuse surfaces, not from a picture: reflections on glossy things are not seen.

CPU only: `par_map` over the grid points. GPU compute, which queries.md names for this row, is not needed for
rooms (**Assumption**, measured in commit 6, with furniture in commit 11 and for the year in commit 18, the one
place it may be needed).

### Plugin `lighting`

`crates/openecraft-api/src/builtin/lighting.rs`, `CtxSpec` commands: `list_lighting` (rooms with inputs),
`set_room_lighting`, `set_luminaire`, `calculate_lighting` (room or level, scene with date, time and sky,
quality; returns the results, optionally the grid), `estimate_luminaires`, `arrange_luminaires`; stage 2:
`add_obstruction` / `set_obstruction`, `add_task_area` / `set_task_area`, `add_observer` / `set_observer`,
`add_escape_route` / `set_escape_route`, `set_glazing`, each with its delete; stage 3: `set_time_zone`,
`set_weather` (as `set_floor_plan` takes its picture, **Assumption**), `set_shade`, `sun_position`,
`calculate_daylight_year`. Report `lighting` (the table of the bottom pane) with declared reads. Check `lighting`
with declared reads, on inputs only: luminaire without a light distribution, room with luminaires but no use,
luminaire outside its room, a scene with sun but a plot without a place, a weather file from another place
([decision 4](#decisions-for-the-maintainer)); stage 2 adds the check `emergency_lighting`, which is quick enough
to give its verdict. Exporters: the lighting report and the hand-over files. All existing extension kinds: the
registry and `API_VERSION` stay. The command context has no progress or cancel: the command line calculates in
one call, the editor as a job.

## Steps (one pull request, one commit each)

One draft pull request into `master` ([decided](#decided-2026-12-06)), opened with commit 1. Its description holds this plan in short and where the work stands, and is updated with
every commit. Every commit builds, passes the tests and clippy of the crates it touches and leaves the editor
usable, so the pull request is reviewed commit by commit. The full gates (`cargo test --workspace`, the clippy
runs of the workspace and of the web target) run in the last stage, before the pull request leaves its draft
([decided](#decided-2026-12-06)); what they find then is fixed in commits of its own. `master` is merged in at
least weekly (the catalogs by `tidy`). One entry of `CHANGELOG.md` and one `docs/features/lighting.md` in four languages grow with the
commits; every commit adds its texts to the catalogs of the four languages and, where possible, the 16 others
(then `subset.py` for Chinese, Japanese and Korean). The description of the pull request lists per commit what
was tested.

### Stage 1: artificial light in empty rooms

#### Commit 1: Photometry library
`openecraft-parts/src/photometry.rs` with `photometry/tests.rs`: types, both readers, symmetry, interpolation, flux.
Tests: small LDT and IES files written for the tests (no manufacturer files in the repository), flux of a known
distribution, a file with each symmetry, broken files refused with a message.

#### Commit 2: Photometry on parts
`Part.photometry`, `AttachmentKind::Photometry` (server and client together, `openecraft_parts::api`), "Assign
light distribution" and the polar diagram in the part editor (`openecraft-ui`, so the parts manager has it),
generated distributions for the `GEN.LAMP-*` parts, a tool of the command line to assign a file. Tests: a part
round trip with photometry, the server keeps and returns the file, old projects and databases open unchanged.

#### Commit 3: Rooms, luminaires and the plugin
`RoomLighting`, `PanelItem.drop` (drawn in 3D and on the plan), the requirements table, plugin `lighting` with
`list_lighting`, `set_room_lighting`, `set_luminaire` as typed ops, the check on inputs. Tests through `Plugins`;
the check stays off `reads_everything.txt`; samples stay free of warnings.

#### Commit 4: Direct light
`lighting/{scene,grid,direct,result}` and `calculate_lighting`, with the indirect part as one average value
(reflected flux spread over the room). Tests against closed forms: a point source over a plane, a diffuse disc on
its axis, a wall that shades half a room, the grid of an L-shaped room. Tolerance 1 %.

#### Commit 5: The Lighting area
`Workspace::Lighting`, dock tree, context tab, commands, the two panes in their section of View › Panes,
`Pane::LightingView` with `LightingUi` in 2D for one level (rooms, the map through `render::Draw`: bands,
isolines, values, legend; pan, zoom, pick, move a luminaire, the value under the pointer), `Session` slots per
room (input hash, earlier result while computing), progress and Cancel in the status bar. Shell tests updated
(`Workspace::ALL` 8, `ToolPane::ALL` 45, the count of panes that are no tools 5 to 6, context tabs, key tips, one
place per command, one command per pane); `docs/user-interface.md` in four languages. `lighting_ui/tests.rs` for
what needs no window: picking, plant and screen coordinates, the bands of a known result. Verified in the web
editor: move a luminaire, the map follows.

#### Commit 6: Reflected light
`lighting/indirect` with partial results (the map refines on screen, the first caller of `Ctx::partial`), cancel
within a round. Tests: energy balance of a closed room (average indirect illuminance against the closed form),
the chosen reference cases ([decision 3](#decisions-for-the-maintainer)), the same numbers native and WASM, cancel
stops in a test. Measured: rooms of 20, 200 and 2,000 m², native and in the browser; a limit for the browser if
it blocks input before 1.6.

#### Commit 7: Levels side by side and 3D
The view shows several levels beside each other, and the rooms in 3D with the illuminance of their surfaces as
colours (results of commit 6), with the same legend. First: whether the scene and camera of the layout space
serve a second view; if not, the 3D part moves behind commit 10 and this commit keeps the levels. Tests: the
colours of a surface follow its values, the legend is the same in 2D and 3D.

#### Commit 8: Estimate and arrange
`estimate_luminaires` and `arrange_luminaires` (a regular field for a required illuminance, written as items),
the Arrange button. Test: the arranged room reaches its requirement in the calculation.

#### Commit 9: Report, example, documentation
Report `lighting`, exporter of the lighting report (each room: plan with the map, table, inputs, the note that it
is an estimate) to PDF and SVG, an example project "Office lighting" (next level of `EXAMPLES`, README row, its
test is the roadmap's done-when), `docs/features/lighting.md` in four languages (`DOCUMENTS` 24), plugins and
command-line documents, README, the entry of `CHANGELOG.md`.

#### Commit 10: Hand-over to DIALux and Relux
Exporter of rooms (outline, height, name, doors, windows) and luminaire positions (article, light distribution).
STF first, IFC with storeys and `IfcSpace` second ([decision 5](#decisions-for-the-maintainer)). Done only when the
files were opened in DIALux evo and ReluxDesktop and the rooms and luminaires stood where they stand here.
Found so far, not tried: DIALux evo reads IFC 2x3 and takes its spaces, luminaires in IFC are limited; STF is
documented for DIALux; ReluxDesktop reads IFC since 2024 without luminaires, and gbXML.

### Stage 2: furniture, glare, emergency lighting, daylight factor

Every commit from here on extends the report, the example "Office lighting" and the documents with its part.

#### Commit 11: Furniture and task areas
`Enclosure.obstructions` and `task_areas`, their commands, drawing and moving them in the view (2D and 3D),
`lighting/visibility` used by `direct` and `indirect`, furniture as patches, results and requirement per task
area. Tests: the shadow of a box under a point source against the closed form, the energy balance of a room with
a box, a task area under a shelf, a standing cabinet counted once. Measured again: a room of 200 m² with 50
boxes; this is where reflected light gets expensive, and where a limit or a coarser mesh is set if needed.

#### Commit 12: Glare
`lighting/glare`, `Enclosure.observers` and their commands, seats in the view, the map "Glare" (the value at each
seat, worst direction), UGR and its limit per room in the results, the report and the requirements table. Tests:
one luminaire and one seat calculated by hand in the test, a seat that turns away, a luminaire outside the range
"not rated", a luminaire hidden by a shelf does not glare.

#### Commit 13: Emergency lighting
`Level.escape_routes`, open areas, high-risk task areas, the emergency flux of parts and placed luminaires, the
scene Emergency, `lighting/emergency`, routes drawn in the view, check `emergency_lighting` with declared reads
(too dark, too uneven, no luminaire at an exit or bend), rows of the results and the report. The required values
are data rows like the uses ([decision 9](#decisions-for-the-maintainer)). Tests: a row of points under one
luminaire against the closed form, a route through two rooms, an open area with its border, a normal luminaire
does not count.

#### Commit 14: Daylight factor
Glazing data of windows and roof windows with `set_glazing`, `lighting/daylight` with the overcast sky, the scene
Daylight factor with average, median and the share of the room above a target, the target per use. Tests: a point
under the open sky has 100 %, a rectangular opening under an even sky against the closed form of its
configuration factor, a roof window and a wall window of the reference cases
([decision 3](#decisions-for-the-maintainer)), a darker glazing lowers every value by its factor.

#### Commit 15: Daylight from outside in, and both lights together
The other buildings of the plot and the own roof as what hides and reflects the sky; the scene "Normal with
daylight" at a typed illuminance outside; in the results, per room, the daylight factor against a target derived
from a typed median illuminance outside (from commit 18 on taken from the weather file when there is one). Tests:
a wall in front of a window against the closed form, the sum of both scenes, a room without windows has zero.

### Stage 3: sun, skies, a year of weather, glare from windows, blinds

#### Commit 16: Sun and skies at a moment
`lighting/sun` and `lighting/sky` with the standard skies, the time zone, the sun as a beam in `daylight` with
the glass passing less at flat angles, the scene "Daylight at a moment" with date, time and sky in the ribbon,
the slider for the time of day, patches of sunlight in 2D and 3D, hours of sun of a room on a day, `sun_position`,
the check for a missing place. Tests: the sun at noon on the equator at an equinox, its height at both solstices
for a known latitude, sunrise due east at an equinox, north of the plot turns the patches; the luminance of each
sky summed over the dome against its closed form (overcast) and against the diffuse light it was made for; a
patch of sunlight on the floor against the geometry of window and sun; a point in the open at noon against the
light of sun plus sky.

#### Commit 17: Blinds
`shade` on windows and roof windows with `set_shade` and presets, `lighting/shade`, blinds drawn in the view and
set in the right pane, used by the scenes of daylight (the daylight factor stays without blinds, as it is
defined). Tests: a fabric lowers every value by what it passes, and its openings still pass a sunbeam; slats
below their cut-off angle pass the sun, above it none; flat open slats against the closed form of two parallel
strips; closed slats pass only what they scatter; a blind half lowered shades the upper half of the window.

#### Commit 18: A year of weather
The EPW reader and `Layout.weather` with `set_weather` and a tool of the command line that takes the file, the
Perez sky and its luminous efficacy in `lighting/sky`, `lighting/year` with daylight coefficients and the rule
of the blinds, `calculate_daylight_year`, the hours of use per use, the scene Year with the maps (daylight
autonomy, hours of sun), `ToolPane::LightingYear` (`ToolPane::ALL` 46), the yearly rows of the results and the
report. A job with progress, partial results by month and Cancel; its result is kept by input hash and survives
changes to the luminaires. Tests: a weather file written for the test (none from a third party in the
repository; the example builds a year from the clear sky and a pattern of clouds); a point in the open reaches
exactly the share of hours the file itself gives; the sum of the Perez sky over the dome is the diffuse light of
the hour; one hour through the coefficients equals the same hour calculated directly (commit 16); the blind rule
lowers the hours too bright. Measured: the year of a room of 20 and of 200 m², native and in the browser, and
what the cache has to hold.

#### Commit 19: Glare from windows
`lighting/window_glare`, daylight glare probability and its class at the seats for the scene "Daylight at a
moment" (map "Glare"), over the year the share of the hours of use above the threshold per seat, in the results,
the year pane and the report; blinds lower it. Tests: one window and one seat calculated by hand in the test, a
seat that turns its back to the window, the sun in the field of view is intolerable, a lowered blind takes the
class down, the yearly share of a seat against a count over the hours of a small weather file.

Order and dependencies: 1 to 4 need no view; 13 needs only 4 and 5; 12 and 14 need 6 and are better after 11;
16 needs 14; 17 needs 16; 18 needs 16 and 17; 19 needs 12 (seats) and 18.

## Decided (2026-12-06)

1. **Centre view: a view of its own** (`Pane::LightingView`), with levels side by side and colours in 3D, not a
   layer on the installation-plan page. It costs commit 7 and the room drawing without a page.
7. **Furniture, glare, emergency lighting and daylight are part of 6.5.** The item grows from L to XL.
8. **Daylight in full:** the daylight factor, then sun, clear skies, a year of weather, glare from windows and
   blinds (stage 3).
16. **One pull request, one commit per step.** The stages are where it could be cut into three pull requests
    without rework, should the review ask for it.
17. **Against `master`, not `develop`:** the branch starts from `master` and the pull request goes into it.
18. **The full tests wait for the last stage.** Until then a commit is tested with the crates it touches. The
    rules that only the full run checks (catalogs, glyphs, conventions, layers, the samples) can break unnoticed
    in between and are repaired at the end.

## Decisions for the maintainer

2. **Requirements table.** EN 12464-1 is a paid standard. Recommended: a short list of commonly published values
   (office 500 lx and UGR 19, corridor 100 lx, …), every value editable per room, the standard named, not
   reproduced.
3. **Reference of the done-when.** Recommended: closed forms as the gate in CI, plus the analytical cases of
   CIE 171:2006 for artificial light and daylight (paid report, no official errata, Table 19 known wrong;
   **Assumption**: its daylight cases cover roof and wall openings with and without glazing). A DIALux run of the
   example recorded once in the pull request as a comparison; the reporter of #278 could run it.
4. **Verdict as a check.** The checks run after every edit, so the check reads inputs only and the verdict
   ("310 lx of 500") is in the pane and the report. If commit 6 shows a quick calculation fits the speed budget,
   the check gives the verdict too. Emergency lighting is direct light only and gives its verdict as a check from
   the start.
5. **Hand-over format.** STF carries luminaire positions and is made for this hand-over; IFC is the newer way but
   neither tool takes luminaires from it reliably. Recommended: STF first.
6. **Photometry embedded in the part** (recommended, as the 3D model) or only an attachment on the server, which
   would leave a project without its data when the server is away.
9. **Values of emergency lighting.** EN 1838 is a paid standard with a newer edition; which edition's values ship
   as defaults has to be read from the standard, not from memory. Recommended as with decision 2: commonly
   published values (1 lx on the centre line of a route, 0.5 lx in open areas, 40 : 1) as editable data rows.
10. **Furniture as boxes** (recommended) or with the 3D models of parts. Boxes are enough for shadows and keep
    the reflected light fast; a part's model can give its box.
11. **Seats for glare.** Recommended: assumed seats on a grid when none is placed, so every room has a value
    without work; placed seats replace them. The alternative, the table method per luminaire in a standard room,
    rates the product, not the room.
12. **Sky of an hour of weather.** Recommended: the Perez all-weather model, the one the common daylight tools
    use, so results can be compared with them. Its table of coefficients comes from a published paper and has to
    be typed from the source, not from memory.
13. **Weather files.** Recommended: the user picks an EPW file (free ones exist for most places, among them from
    the PVGIS service of the European Commission); none is shipped, because their licences differ. The reduced
    year is kept in the project so that it opens elsewhere with the same results.
14. **Blinds over the year.** Recommended: all blinds of a room move together, lowered while the sun reaches the
    working plane, which doubles the cost of the year instead of multiplying it per window. Alternative: blinds
    only as set by hand, which makes the year say too much glare and too much light.
15. **Measure of glare from windows.** Recommended: the daylight glare probability, which the daylight standard
    (EN 17037) uses, in full for a moment and in its simple form over the year. Its constants come from the
    published papers and have to be typed from the source. The values of the thresholds are data rows like the
    other requirements.

## Risks

- **One large pull request:** it lives for months beside `master`. The shell tables, the catalogs and the
  conventions lists (`legacy_writes.txt`, `panes_on_app.txt`, counts of `ALL`) are where it will meet other work;
  weekly merges keep the conflicts small. With the full tests only at the end ([decided 18](#decided-2026-12-06))
  the last stage carries the repairs of all three, and a cut at a stage border needs the full run first. The review is by commit; the description says what each one tested.
- **Browser:** without worker threads the calculation blocks the page; commit 6 measures and limits it, commit 11
  again. The year (commit 18) may be too slow there before 1.6 and is then offered on the desktop only, with a
  message in the web editor.
- **Furniture and speed:** every visibility test meets every box; the grid over the room and a coarser mesh for
  reflected light keep it bounded, measured in commit 11 before glare and daylight build on it.
- **The year and memory:** one channel per patch of the sky multiplies the memory of the reflected light by the
  number of sky patches, twice with blinds; commit 18 measures it and coarsens the sky or the mesh if needed.
- **Rooms today:** right angles only, walls without thickness; sloped ceilings are calculated flat at the room
  height until a later step. Without wall thickness a window has no reveal, so daylight and sun near windows come
  out a little high until 6.20, which changes the scene builder and nothing else.
- **Glare outside its range:** UGR is defined for a range of luminous areas; small spots and large luminous
  ceilings are "not rated" rather than wrong numbers. Glare from windows is calculated from diffuse surfaces:
  a reflection of the sun on a desk or a façade opposite is not found.
- **References for stage 3** are thinner than for artificial light: sun and skies have closed forms, the year
  and the glare are checked against themselves (an hour through the coefficients against the same hour directly)
  and by hand. A comparison with a daylight tool on the example, recorded once, is the outside check.
- **Standards:** the required values of four paid standards are data the user can change; the software names the
  standards and does not claim conformity.
- **Files of manufacturers and weather files** vary (broken headers, both IES versions, absolute photometry of
  LED luminaires, missing hours): the readers are tolerant and tested with written cases; real files are tried by
  hand, not committed.
- **Speed tests:** the checks and the report declare their reads; the 1,000-page benchmark has no rooms to slow.

## Later

Mirror-like reflections, fixed shading parts of a façade (overhangs, fins), light control that follows daylight
and its energy over the year, the supply of emergency luminaires (battery times, central systems), safety signs
and their viewing distances, free aiming and tilt of spots, sloped ceilings, light through open doors, exterior
lighting, positions read back from DIALux or Relux, the map as a layer of the installation-plan pages, a demo on
the website, results cache (2.11), jobs in a worker in the browser (1.6), requirements as rule-set files (6.3).
