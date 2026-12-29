# Training Manager

A local Linux desktop application for managing gym exercises and training sessions, built with Rust and `eframe`/`egui`.

## Current Status (Roadmap Step 4)

- **Exercise library core logic** (`src/exercise/`) supporting creating, loading, updating, renaming, and deleting exercises stored as human-editable folders.
- **Main desktop window** (`src/ui/`) with tab navigation (`Exercise Library`, `Training Sessions`, `Training History`, `Settings`) and **Minimize**, **Fullscreen**, and **Exit** controls.
- **Exercise Library tab** with a responsive card grid (image, trimmed tags, trimmed description), search/filter, unfolded detail view, create/edit forms with native image picker (JPG, JPEG, PNG, GIF including animated GIFs), and delete confirmation.
- **Local user profiles** stored in `user-profiles/`. Startup automatically opens the sole profile, asks the user to choose when several exist, or offers profile creation when none exist. Profiles share the root `exercise-library/`; profile-specific session and history data lives under each profile folder.
- **Training sessions core logic & tab** (`src/training/`, `src/ui/training_tab.rs`) storing uniquely-named JSON files under `user-profiles/<profile>/training-sessions/`. Supports standalone exercises and loops (with repetitions, sets, optional weight, optional duration, and order), responsive card grid with search, unfolded detail view, create/edit builder, delete confirmation, and a live guided session runner (highlighted current exercise, full timeline, configurable grace-period duration timer, alteration fields, and early-end summary).
- **Training history persistence & tab** (`src/history.rs`, `src/ui/history_tab.rs`) saving completed training sessions (including partial sessions ended early or on app exit, with recorded alterations) to `user-profiles/<profile>/history/training-history-<year>.csv` and displaying expandable cards for the current year starting from most recent.

## Exercise Library Format

Exercises live inside the shared `exercise-library/` folder at the application data root. Each exercise has its own uniquely-named subdirectory (checked case-insensitively):

```text
exercise-library/
  Push-Ups/
    Image.png          # Image.{jpg,jpeg,png,gif} (matched case-insensitively)
    description.txt    # Plain-text description
    tags.txt           # Space-separated tags
```

Profiles are stored as named folders under `user-profiles/`. Profile names are trimmed, cannot contain path separators, and must be unique without regard to case.

All filename, extension, tag-uniqueness, and folder-name-uniqueness checks are case-insensitive. Invalid folders are skipped on load and surfaced as collapsible warnings in the UI.

## Building and Running

Requires Rust (`rustc` and `cargo`):

```bash
cargo run
```

## Running Tests

```bash
cargo test
```

## Architecture

- `src/exercise/model.rs`: `Exercise`, `ExerciseInput`, `ExerciseError`, and case-insensitive validation/parsing helpers.
- `src/exercise/library.rs`: `ExerciseLibrary` filesystem CRUD operations.
- `src/profile.rs`: Local profile discovery, creation, and case-insensitive lookup.
- `src/training/model.rs`: `TrainingSession`, `SessionItem`, `SessionExercise`, validation, and summary formatting helpers.
- `src/training/storage.rs`: `TrainingSessionStore` JSON CRUD operations inside each profile's `training-sessions/` folder.
- `src/training/runner.rs`: `flatten_session`, `ExerciseTimer` (with grace period), and `ActiveSession` runtime state.
- `src/history.rs`: `HistoryEntry`, `HistoryStore` yearly CSV persistence, RFC 4180 escaping/parsing, and UTC timestamp helpers.
- `src/ui/app.rs`: Main window shell, navigation tabs, and window controls.
- `src/ui/profiles_screen.rs`: Greeting screen with profile selection and new profile creation.
- `src/ui/exercise_tab.rs`: Exercise card grid, detail view, create/edit form, and delete confirmation dialog.
- `src/ui/training_tab.rs`: Training sessions card grid, detail view, loop/exercise builder form, delete confirmation, and live guided workout runner.
- `src/ui/history_tab.rs`: Current-year training history card list (most recent first) with search and expandable details.
- Images (PNG, JPEG, animated GIF) are loaded and cached via `egui_extras`.
