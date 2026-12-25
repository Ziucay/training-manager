# Training Manager

A local Linux desktop application for managing gym exercises and training sessions, built with Rust and `eframe`/`egui`.

## Current Status (Roadmap Step 2)

- **Exercise library core logic** (`src/exercise/`) supporting creating, loading, updating, renaming, and deleting exercises stored as human-editable folders.
- **Main desktop window** (`src/ui/`) with tab navigation (`Exercise Library`, `Training Sessions`, `Training History`, `Settings`) and **Minimize**, **Fullscreen**, and **Exit** controls.
- **Exercise Library tab** with a responsive card grid (image, trimmed tags, trimmed description), search/filter, unfolded detail view, create/edit forms with native image picker (JPG, JPEG, PNG, GIF including animated GIFs), and delete confirmation.
- **Local user profiles** stored in `user-profiles/`. Startup automatically opens the sole profile, asks the user to choose when several exist, or offers profile creation when none exist. Profiles share the root `exercise-library/`; profile-specific session and history data lives under each profile folder.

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
- `src/ui/app.rs`: Main window shell, navigation tabs, and window controls.
- `src/ui/exercise_tab.rs`: Exercise card grid, detail view, create/edit form, and delete confirmation dialog.
- `src/ui/image_cache.rs`: PNG/JPEG/GIF decoder and GPU texture cache (with GIF animation support).
