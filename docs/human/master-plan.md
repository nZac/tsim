# Master Development Plan

## Major Milestones

### Fire (v1)

1. Build the  apparatus required to:
    1. Launch the app in a window
    2. Make it full screen
    3. Show the start menu
    4. Generate a "world"[^1]
    5. Move around that world, including rotation
    6. Save
    7. Exit
    8. Reopen a saved world

2. Build a CI pipeline to generate the game for Mac OS

3. Build the game documentation that explains how to play and will eventually be
   published.

4. An interactive development guide to the codebase.

[^1]: What a world is should be incredibly basic at this point... even just a
    black screen is fine with a single sprite rendered and the world id. just
    something sufficient to demonstrate rotation works.

### Metal (v2)

1. Build the apparatus required to:
    1. Generate a world with height, width, and depth. Build a simple screen in
       the menu to select the options, for the world. These should be simple: S,
       M, L, XL, 2XL. Add a slider with 5 steps which changes the percentage of
       water to dry ground.
    1. Control that generation with a seed to enable regeneration of the exact
       same world.
    1. Render land and water sprites on the world [^2]



[^2]: Use these for the land & water: https://screamingbrainstudios.itch.io/iso-overworld-pack
