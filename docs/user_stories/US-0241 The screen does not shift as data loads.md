---
type: user-story
status: accepted
feature:
  - "[[app-startup]]"
  - "[[library]]"
related:
  - "[[US-0238 The app opens straight into the library without a loading screen]]"
---
As a User
I want what is on screen to appear all at once, without the layout jumping as pieces arrive
so that I can read and tap without things moving under me

Notes:

- **What is on the screen loads in one go.** The data that decides what is shown, such as the library list and which playlists there are, loads together with the UI held back until it has, so a list never grows or shrinks after it appears. This matters less for local data, but is noted as a rule. With no loading screen ([[US-0238 The app opens straight into the library without a loading screen]]) the wait has to be too short to see.
- **Data that arrives later gets a placeholder of the same size.** A field whose size is known, such as a row's count, its artwork or a line of text, holds its space with an empty placeholder and fills in when it is ready, so nothing moves. The library's playlist rows are the example: their counts appear as each resolution completes ([[playlists-playback]]).
- Data that isn't visible may load in the background, quickly.
- Open: what counts as visible for a long list ([[app-startup]]).
