# Understanding the proposed structure

This is a walkthrough of a proposed refactor, not an implementation. We will start with two ideas: give engine access a clear home, then give your library a central owner. The earlier example introduced too many supporting types at once; you do not need to understand or introduce all of them to take the first step.

**1. Start with what your code already does**

Your library currently does several jobs in `lib.rs`:

- Finds the engine and resolves function addresses.
- Stores those addresses in separate global variables.
- Reads player information from engine memory.
- Decides which players to draw and calculates their rectangles.
- Receives engine callbacks and calls the original functions.

Each job is reasonable. The difficulty is that their relationships are implicit. A drawing function reaches into several globals, and its caller cannot easily see what must have been initialized first.

The purpose of the proposed structure is to make those relationships visible in the code.

**2. Give engine access a home: `EngineApi`**

Think about your cached `GET_MAX_CLIENTS`, `GET_ENTITY_BY_INDEX`, and `GET_SCREEN_INFO` functions. They are all ways to talk to the same engine. An `EngineApi` groups them together.

A small illustration, with most fields deliberately omitted:

```rust
struct EngineApi {
    get_max_clients: GetMaxClientsFunction,
    get_entity_by_index: GetEntityByIndexFunction,
}
```

These fields hold function pointers. The struct does not contain the players or the game world. It contains the means to ask the engine about them.

An `impl EngineApi` block is where you put operations that use those fields. For example, the responsibility of `get_player_info(index)` can become `engine.player_info(index)`. The method gets its dependencies through `self`, instead of finding unrelated globals.

The real implementation also needs to retain the loaded modules and validate memory access. Those requirements belong behind this interface. Moving a pointer into a struct does not, by itself, make it safe to call.

**3. Understand what “data contract” means here**

A contract is a promise that other code can rely on.

For `EngineApi`, the intended construction promise is: “If you have this value, its required functions have been resolved for the supported engine build, and the modules containing them are kept alive.”

That suggests a constructor whose result has this shape:

```rust
Result<EngineApi, InitError>
```

On success, the caller receives a complete engine interface. On failure, it receives an explanation and does not receive a partially initialized interface. A temporary “engine is not ready” failure can be retried later.

Private fields make this meaningful: other modules cannot build an arbitrary `EngineApi` from unchecked addresses. The constructor controls how a valid value is created.

There are actually three contracts in this project:

| Contract | Example | Where it belongs |
|---|---|---|
| Binary layout | The fields of `ClEntity` match the C structure | Raw FFI declarations and layout checks |
| Initialized dependencies | Required engine functions are available and remain loaded | `EngineApi` construction and ownership |
| Valid use | An engine call happens on the permitted thread and callback phase | Engine access methods and hook lifecycle |

The constructor can establish initialization. It cannot automatically guarantee that every future call happens at a legal time. That last responsibility must also be enforced or explicitly documented at an unsafe boundary.

**4. Give your library a central owner: `Runtime`**

Once engine access has a home, your library needs a place to hold that interface and its own settings:

```rust
struct Runtime {
    engine: EngineApi,
    config: OverlayConfig,
}
```

This is the equivalent of the `AppState` you had in mind. `Runtime` is simply a name; `AppState` or `ClientContext` could also work.

Here, “owns” has a concrete Rust meaning: the `EngineApi` value is stored inside `Runtime`. Passing it into the runtime transfers that value. It does not copy the engine, allocate a second game, or require a `Box` or `Arc`.

The game engine still owns the live entities. Your runtime owns the interface used to access them and the settings for your drawing behavior.

A `Runtime::redraw` method can coordinate one redraw: read what is needed, decide what to display, and ask the engine to draw it. Its job is to put the steps in order. Address lookup and raw pointer handling stay inside the engine interface.

**5. Separate long-lived dependencies from one frame's data**

The engine interface usually survives across many redraws. Player positions and screen dimensions are values you obtain for a particular redraw.

That distinction motivates a `FrameSnapshot`: a small Rust-owned collection of the data needed now. It might contain the screen size, the local player's team, and each relevant player's position and alive/dead status.

For example, “player 7 was at this position when sampled” is a snapshot value. A pointer into the engine's live entity array is an ongoing connection to foreign memory. Copying just the required fields lets drawing calculations use ordinary Rust values after those reads finish.

A snapshot does not make the original reads safe or automatically atomic. They still need a valid engine phase. It also does not have to copy the entire `ClEntity` or the entire game world.

Introduce this type when separating data collection from drawing makes the code easier to follow. It is not required just to group function pointers into `EngineApi`.

**6. Follow one redraw from beginning to end**

Suppose the engine invokes your HUD hook:

1. The hook calls the original HUD function and saves its return value.
2. Once engine access is valid for your drawing work, the hook asks the runtime to handle the redraw.
3. The runtime uses its `EngineApi` to obtain screen and player data.
4. If no local player is available yet, it skips this frame normally.
5. Drawing logic borrows the captured data, filters players, and calculates rectangles.
6. The engine interface performs the actual drawing calls.
7. The hook returns the original HUD function's result.

The relationship looks like this:

```text
HUD callback
    │
    ▼
Runtime                 coordinates the work
    │
    ├── EngineApi       reads engine data and performs engine calls
    │
    ├── FrameSnapshot   holds values sampled for this redraw
    │
    └── drawing logic   uses those values and the configuration
```

To read a future usage example, focus on these expressions:

| Expression | Meaning |
|---|---|
| `Runtime::new(engine, config)` | Move the engine interface and settings into their owner |
| `runtime.redraw(...)` | Ask that owner to coordinate one redraw |
| `engine.capture_frame(...)` | Read the values needed for this frame |
| `draw(&frame, &config, ...)` | Let drawing code borrow the values without taking ownership |

These are illustrative names, not existing methods or complete signatures. The omitted arguments may carry the engine-access requirements. Borrowing with `&` avoids transferring ownership; it does not establish foreign-thread safety.

**7. Understand why the previous example had more types**

The earlier proposal showed the eventual pieces together. Each has a purpose, but most can wait until the central relationship is clear:

| Proposed piece | What it means | When to introduce it |
|---|---|---|
| `EngineFunctions` | Groups the function-pointer fields within `EngineApi` | If the engine interface becomes difficult to navigate |
| `LoadedModules` | Owns loader handles so cached addresses remain valid | When making module lifetime ownership explicit |
| `PlayerInfoArray` | Encapsulates a verified metadata pointer, layout, and capacity | When isolating metadata reads |
| `Overlay` | Holds drawing behavior and any drawing-specific state | When drawing deserves its own component; free functions also work |
| `PlayerIndex` | A checked type for valid player indices | When preventing invalid or mixed-up indices |
| `RedrawAccess` | Evidence that access is permitted during this callback | Only after designing the actual thread, phase, and reentrancy rules |

You do not need an `Overlay` object merely to call drawing functions. Likewise, an extra `EngineFunctions` wrapper is optional: the first `EngineApi` can hold its function pointers directly.

The earlier `RedrawAccess` example was particularly advanced. Such a token only helps if its creation is restricted and its guarantees are real. A name or an empty struct cannot prove that the caller is on the engine thread.

**8. Decide where the runtime lives separately**

Owning the data and making it accessible from a C callback are two different questions. The structs answer the first; hook lifecycle and storage answer the second.

A C callback does not automatically receive a Rust `&Runtime`. Some part of the hook integration must retain the runtime and find it when the callback runs. Before choosing a global or thread-local storage mechanism, establish which thread runs the hook, whether calls can overlap, and whether an engine call can invoke your hook again before returning. That last case is called reentrancy.

`OnceLock` can coordinate publication of a value, but it does not make engine operations thread-safe. A mutex only protects accesses that participate in that locking protocol. Avoid keeping a mutable runtime borrow or lock across foreign calls that can reenter the hook.

All callback dependencies must be available before the hook becomes reachable. They must remain alive while it can run. If the library supports teardown, removal of the hook and completion of in-flight callbacks must precede releasing those dependencies.

These are implementation requirements to settle before calling the wrapper safe. They do not change the basic ownership relationship between `Runtime` and `EngineApi`.

**9. Let the files follow the responsibilities**

You can first introduce the types inside the current file. A struct groups data and behavior; a module groups related code and controls visibility. Splitting files becomes useful once those responsibilities are clear.

A possible destination is:

```text
src/
├── lib.rs                   module declarations
├── goldsrc_entity_types.rs  raw C layouts and function signatures
├── engine.rs                engine initialization and access
├── runtime.rs               central ownership and redraw coordination
├── overlay.rs               rectangle calculations and rendering behavior
└── hooks.rs                 C callbacks and hook installation
```

Keeping the existing `goldsrc_entity_types.rs` name is fine; `ffi.rs` would just be an alternative name for that responsibility. There is no need to rename it to make this design work.

For the first learning-sized change, focus on collecting the engine function pointers into `EngineApi` and understanding how a caller receives that value. Next, introduce `Runtime` as its owner. Then move redraw coordination there. Snapshot extraction and a separate drawing component can follow when their purpose is clear. The soundness findings in [revide.md](revide.md) remain requirements throughout that refactor.

For background, the [Rustonomicon's FFI discussion](https://doc.rust-lang.org/nomicon/ffi.html) explains foreign interfaces and wrappers, the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/type-safety.html) describe newtypes, and the [OnceLock documentation](https://doc.rust-lang.org/std/sync/struct.OnceLock.html) explains initialization storage.
