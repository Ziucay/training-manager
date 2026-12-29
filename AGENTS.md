# Project overview

This is a desktop application for managing training sessions. It is targeted to linux OS. 

## Exercise library

It allows user to add new gym exercises to it's exercise library. Exercise library is just a folder named "exercise-library". It stores all exercises.

Gym exercise should have: an image(JPEG,PNG, or GIF), a description, tags(hands, legs, easy, hard, weights, cardio, etc)

To keep things human editable, image, description, and tags of one exercise should be in the same folder. Folder names should be unique(it will be important for following feeatures). Description and tags should be separate .txt files. Description is just a plain text, tags is a set of words separated by a space. Image file should be named "Image" + ".jpg\.gif\.jpeg\.png". Description file should be named "description.txt". Tags file should be named "tags.txt". Make all correctness checks case-insensitive.

## Training session

Training session is a list of exercises to follow during training. Each exercise should have - number of repetitions, number of sets, weight(including no-weights option), duration(including no specified duration option), order. Subset(or all) of the exercises can be combined into a "loop" - a bunch of exercises meant to be done several times one after another. Loop should also have number of sets. 

Example of training with loops, and sets:

let's say, we have four exercises: sit-ups, push-ups, superman, deadlift. The training session may look like this:

(15x sit-ups, 1 set; 10x push-ups, 1 set, 10x superman, 1 set) in 3 loops; 5x deadlift, 3 sets

So, the user will have to do 15x sit-ups, 10x push-ups, 10x superman, and repeat 3 times. Then, he has to do three sets of 5x deadlifts. Note: for simplicity, i didn't elaborate weights or duration in this example, but in real scenario they should also be included. Also, this example is in plain text format, in code it should be structured as JSON. This will be the training session description. 

Training sessions are stored in "training-sessions" folder. each training session is just a uniquely-named JSON file.
Training sessions are not shared between users, so "training-sessions" folder is inside user's profile folder.


## User profiles

The app supports creating and choosing user profiles. User profile consists of: name of the profile. Also, each user profile has it's own history of exercises and training sessions. Each user's profile folder is stored in "user-profiles" folder and has same name as user profile.

User profiles do not have any kind of authentication. The app is meant to be fully local, so no need for data encryption or passwords for profiles. 

### Training history

Training history is a collection of all previous training sessions. As this part not meant to be edited manually, it can be stored more effectively. It is stored as a CSV file with training sessison name, training session description, and timestamp. The name of CSV file should be "training-history-" + year. 

Training history files are stored in "history" folder inside user's profile.

# Project UI

## Greeting

On start, user is welcomed with greeting screen. If there's no user profiles yet, there's UI to create one. If there is only one user profile, skip greeting screen and use the only existing profile. If there's more than one user profile, let user choose which he wants to use right now.

## Main screen

Main screen has several tabs: Exercise library, training session library, trainings history, and settings. In additions, it has regular exit, minimize, and fullscreen toggle button.

### Exercise library

It shows all exercises in library as cards, with picture on top, followed by tags, and then description. If there are many tags or long description, it can be trimmed to the size of the card, with only the first tags or start of description shown. Also, it has the button to create new exercise. By clicking on the card, full exercise description unfolds. In unfolded screen, there's button to edit and delete exercise.

### Training sessions

It's mostly the same as exercise library, but with training sessions instead. In addition, when you unfold the training, there's button to start it. If clicked, training session UI appears

#### Training session UI

After the start of the session, the UI hishlights the current exercise, and also shows timeline of whole session. If a person alterated the exercise(for example, did less repetitions or adjusted weights in real life), there should be fields to remember this(if fields are empty, assume there were no alterations). At the end of the training, the training session is saved in user's history. If user ended session before completing all exercises or app closed before, save only those exercises that were completed in the history.

If exercise has duration, start the timer for the following duration with configurable grace period(time beyond exercise duration to allow user to prepare).

After exercise is done, user clicks next for the next exercise.

### Training sessions history

Training sesions history shows cards of all previous training sessions for the current year, starting from recent.

### Settings

Settings should include all necessary options for a user to configure. They should be saved as a JSON in user's profile. So far there's no specific list of that should be in the settings, so it's allowed to add all that seems reasonable.


# Tech stack

- Rust

If needed, you may use other Rust libraries and frameworks. Try to keep to more popular and documented libraries.


# Architecture

- Keep the usual app architecture for Rust projects, as suggested in official documentation.
- Try to keep different concepts in separate files, for modularity and ease of testing.
- Separate UI from core logic components.
- Reuse existing components before creating new ones.
- Avoid introducing circular dependencies.
- Do not duplicate existing functionality.

# Testing

Add unit tests for all parts of the code whenever looks reasonable.

- Add tests for new functionality.
- Update existing tests when behavior changes.
- Run relevant tests after modifying code.
- Do not remove tests just to make the test suite pass.
- Include regression tests for bug fixes.

# Coding conventions

Keep to the Rust's most popular coding conventions, rely on official sources and documentation

# Important Rules

- Never expose API keys, credentials, or secrets.
- Never commit `.env` files.
- Do not introduce new dependencies without justification.
- Do not make breaking API changes without approval.
- Keep things simple. Only add additional services if absolutely necessary.
- Use MCP for git commands if you need to Pull, create PR, etc.
- make changes in new branches with "ai-" prefix, then make a PR to main branch.

# Documentation

- Update documentation when changing public APIs.
- Document complex business logic.
- Keep README.md up to date.
- Include examples for new public functionality.

# Roadmap
Steps specified as (Done) are considered complete, do not reimplement them.

1. (Done) The application has a core logic for exercise library. UI can show exercises, and add new ones. UI can be opened and closed. UI is responsive and resizable reasonably for computer screen. Exercise library tab is fully functional.
2. (Done) The application has a core logic for user profiles. It has functional greeting screen with features described above.
3. (Done) The application has a core logic for training sessions as described. The Training Sessions tab is fully functional. Training history not implemented right now.
4. The application can save training history, The training history tab is fully functional.
5. To be decided later.
