# Rust review

Scope: current `src/lib.rs`, `src/goldsrc_entity_types.rs`, `Cargo.toml`, and the local ABI reference notes. The working tree was clean; no PR diff or base revision was supplied, so this reviews the current implementation. Source line numbers refer to that implementation.

## Strengths

- FFI structures use `#[repr(C)]`, C-compatible scalar types, and explicit `unsafe extern "C"` function aliases. Representing the foreign `dead` byte as `u8` avoids Rust `bool` validity requirements. The `ExtraPlayerInfo` size assertion is a useful initial ABI check.
- `BaseAddressError` derives `Debug` and `thiserror::Error`, providing `Display`, `Error`, and source chaining. A typed error is appropriate here; adding `anyhow` is unnecessary.
- `OnceLock` safely publishes cached Rust values. Small `Copy` address records and fixed-size coordinate arrays are appropriate; there are no gratuitous `.clone()`, `Box`, `Rc`, `Arc`, or `&String` parameters.
- Entity and loader results receive some null checks, and the SDL fallback handles nullable output pointers. There are no production `.unwrap()` or `.expect()` calls; `unwrap_or("")` in maps parsing does not panic.
- Straightforward loops with FFI side effects are readable. Neither iterator chains, `Cow`, nor builders would automatically improve this code.

## Critical Issues / Bugs / Soundness Risks

### 1. High — null function pointers become invalid Rust values

**Locations:** `src/lib.rs:216–219`, `241–244`, `266–268`, `290–292`, `313–316`, `334–340`.

Five resolvers transmute an unchecked address into a non-nullable function pointer. If the engine table is not initialized, constructing a function pointer from zero is already undefined behavior, even before calling it. In the projection resolver, a null `p_tri_api` causes a read near address `0x30` before the later function-pointer null check can help. Initialization runs from the mouse hook without establishing engine readiness.

Check the subtable pointer before accessing its fields and every function address before transmutation. Return typed initialization errors and retry only readiness failures. Null checks are necessary but do not establish mapping validity or ABI compatibility (see issue 2).

### 2. High — fixed offsets are used without enforcing the supported ABI/build

**Locations:** `src/lib.rs:8–16`, `181–194`, `212–218`, `532–575`; `src/goldsrc_entity_types.rs:157–179`, `193–220`; `Cargo.toml:1–7`.

`reference.txt` explicitly describes one i686 build with four-byte pointers. The crate also passes a default x86_64 check, and there is no checked-in target configuration or compile-time target restriction. A 64-bit artifact cannot load into the intended 32-bit process; using these offsets in a different compatible host/build can instead read or overwrite unrelated memory. Discovering a mapping named `hw.so` does not identify its build, prove the offsets, or establish write permissions for the callback slot.

Enforce Linux/x86/32-bit compilation and verify the supported engine/client build before using offsets. Establish the actual ELF load bias, readable table ranges, writable hook slot, and executable function addresses. A mapping check alone still does not prove object identity, initialization, or lifetime. Prefer authoritative headers/generated bindings where available, and compare `size_of`, `align_of`, and critical `offset_of!` values against the exact target C/C++ layout. A total size of 104 alone does not prove `ExtraPlayerInfo` field offsets or the array length of 65. Also establish a process-lifetime module policy or invalidate caches safely when modules change.

### 3. High, conditional on concurrent entry — `OnceLock` does not synchronize engine memory

**Locations:** `src/lib.rs:88–99`, `168–195`, `398`, `421–423`.

The hook installation reads/writes a foreign slot with ordinary accesses. Two callers can both pass the initial `OnceLock` check; one can read the slot while the winner writes it. The engine may also read the slot concurrently. Publishing the original callback in `OnceLock` does not synchronize those accesses.

Likewise, storing an address in `OnceLock<usize>` does not make its pointee thread-safe. `read_volatile` provides neither atomic snapshots nor synchronization with foreign writers. Concurrent unsynchronized engine writes can cause undefined behavior. This is a conditional risk: the repository does not establish whether all relevant operations are confined to one engine thread. See the [Rust volatile-read contract](https://doc.rust-lang.org/std/ptr/fn.read_volatile.html).

Install at a documented quiescent engine-thread point and perform reads during a callback phase in which the engine guarantees the data is stable. Document and enforce thread affinity. A Rust-only mutex or an atomic overlay does not fix foreign accesses that do not participate in that synchronization protocol.

### 4. Medium — the final player slot is skipped

**Location:** `src/lib.rs:389–391`.

`1..clients` excludes `clients`. With a maximum of 32, slot 32 is never inspected; a maximum of 1 yields no iterations. For the engine's one-based player slots, use `1..=clients` after validating the reported maximum against the verified client-array capacity.

### 5. Medium — player metadata resolution silently depends on a developer-specific path

**Locations:** `src/lib.rs:63–85`, `404–407`.

Only `/home/iago/probe/hello_cs/HLCS/game/cstrike/cl_dlls/client.so` is tried. If the loaded client comes from another installation, `RTLD_NOLOAD` lookup fails, metadata remains unavailable, and drawing returns before processing players. The resolver retries silently on every mouse call. The IDE context points to another installation directory, although that alone does not prove which library the current process loads.

Resolve the actual loaded client module, retain its identity, and report the failing module/symbol through a typed error. Both loader routines also retain successful `dlopen` references without an explicit lifetime owner (`src/lib.rs:67–85`, `110–135`); symbol-lookup failure leaks a reference on every retry. Close failed acquisitions and redundant racing acquisitions. For successful lookups, keep an explicit owning module handle alive as long as cached pointers are used; blindly closing all handles would create a lifetime risk.

### 6. Medium — projection arithmetic can abort the host or generate invalid geometry

**Locations:** `src/lib.rs:453–455`, `478–519`; FFI boundary at `581–587`.

The screen-info status is discarded. Projected coordinates are converted to integers without checking finiteness or clipping, then `bottom - top`, `head_x + feet_x`, and edge arithmetic can overflow. Float-to-integer conversion saturates, so extreme projected values can feed integer extrema into these operations. Debug overflow panics can abort at the `extern "C"` boundary; unchecked release arithmetic can produce nonsensical rectangles. `eprintln!` at line 176 is another potentially panicking operation on an FFI path.

Honor the screen-info return contract, require positive dimensions, reject nonfinite projections, clip in floating point, and use checked/wider arithmetic before converting to drawing integers. Keep exported callbacks panic-free in normal failure paths. `catch_unwind` is not a remedy for invalid pointers or abort-mode panics.

### 7. Medium — unsafe contracts are undocumented; output-buffer extent remains unverified

**Locations:** unsafe blocks throughout `src/lib.rs`; exported functions at `141` and `581`; projection buffers at `468–475`; alias at `src/goldsrc_entity_types.rs:19`.

Neither public unsafe function has a `# Safety` section, and unsafe blocks lack `// SAFETY:` explanations covering mapping validity, alignment, initialization, ABI, lifetime, thread affinity, and buffer sizes. Comments must describe established invariants, not merely claim that a pointer is non-null.

The projection output buffers contain two floats. The [Valve triangle API header](https://raw.githubusercontent.com/ValveSoftware/halflife/master/common/triangleapi.h) declares a raw `float *` output and does not specify its extent. The local GDB guide shows a jump to `ScreenTransform` but not its writes. Consequently this review cannot establish whether two floats suffice for this exact binary: if it writes a third component, these calls corrupt the stack. Verify the implementation/disassembly and encode the verified extent in a wrapper; using three floats is a conservative allocation, not proof of the ABI. The C input is also mutable in that header, so the Rust `*const f32` alias needs an explicit verified no-write contract or mutable input storage.

## Idiomatic Improvements

### Code organization

The architecture proposal and usage walkthrough have moved to [structure.md](structure.md). It explains how `EngineApi`, `Runtime`, and frame snapshots relate to the existing code, starting with ownership and responsibilities before introducing additional types.

### Borrow the log buffer instead of allocating

**Location:** `src/lib.rs:46–55`.

`to_string().into_bytes()` allocates solely to pass bytes to `write`. For explicitly best-effort logging:

```rust
fn log(msg: &str) {
    // SAFETY: msg points to msg.len() initialized bytes, remains alive for
    // this synchronous call, and write does not retain or modify the buffer.
    let _ = unsafe {
        libc::write(libc::STDERR_FILENO, msg.as_ptr().cast(), msg.len())
    };
}
```

This intentionally permits partial writes and dropped diagnostics. If complete delivery matters, use a fallible writer with partial-write/EINTR handling; avoid panicking logging in callbacks. Writes can block, so keep diagnostics out of recurring frame paths or rate-limit them.

### Enforce the actual target

Place this at crate root; it does not replace runtime build validation:

```rust
#[cfg(not(all(target_os = "linux", target_arch = "x86", target_pointer_width = "32")))]
compile_error!("This binding requires the validated 32-bit x86 Linux engine build");
```

### Make nullability explicit before creating callable pointers

A concrete helper for an already-validated slot:

```rust
#[derive(Debug, thiserror::Error)]
enum InitError {
    #[error("engine function {0} is not initialized")]
    MissingFunction(&'static str),
}

/// # Safety
/// `slot` must point to an aligned, initialized, readable pointer slot in
/// the verified engine table. No concurrent writer may access it here.
/// A non-null entry must have GetMaxClientsFunction's ABI/signature and
/// remain callable for every use of the returned function.
unsafe fn read_max_clients(
    slot: *const *const libc::c_void,
) -> Result<GetMaxClientsFunction, InitError> {
    // SAFETY: slot validity and synchronization are caller obligations.
    let address = unsafe { slot.read() };
    if address.is_null() {
        return Err(InitError::MissingFunction("GetMaxClients"));
    }
    // SAFETY: non-null is checked; callable address, ABI and lifetime are
    // guaranteed by the caller's validated engine binding.
    Ok(unsafe {
        std::mem::transmute::<*const libc::c_void, GetMaxClientsFunction>(address)
    })
}
```

Avoid a generic `transmute::<usize, T>` resolver: arbitrary `T` has no established function-pointer representation or signature. Group successfully resolved functions into an `EngineApi` value and publish it only when complete. Perform resolution before installing the hook, and retain retryable initialization errors rather than permanently caching a transient failure.

### Read small snapshots instead of entire foreign entities

**Locations:** `src/lib.rs:398`, `413–427`; `src/goldsrc_entity_types.rs:158–179`.

Each entity read semantically copies a large struct including 64 history records and three states. Optimization may eliminate some copying, but narrow field reads reduce validity assumptions too. Do not replace these with long-lived `&ClEntity` references spanning foreign calls that may mutate the object.

```rust
#[derive(Clone, Copy)]
struct EntitySnapshot {
    index: libc::c_int,
    player: libc::c_int,
    origin: [f32; 3],
}

/// # Safety
/// ptr must identify a live entity of the validated C layout. The three
/// fields read must be aligned, initialized, and stable during this call.
unsafe fn snapshot(ptr: *const ClEntity) -> Option<EntitySnapshot> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the caller guarantees the field layout, validity and absence
    // of concurrent writes. No reference survives a foreign engine call.
    Some(unsafe {
        EntitySnapshot {
            index: std::ptr::addr_of!((*ptr).index).read(),
            player: std::ptr::addr_of!((*ptr).player).read(),
            origin: std::ptr::addr_of!((*ptr).origin).read(),
        }
    })
}
```

Fetch the local-player snapshot, local team, screen dimensions, and cached drawing/projection functions once per redraw, outside the player loop. The current local-player and screen-info work repeats for each eligible player. A `PlayerIndex` newtype with checked construction can centralize one-based indexing and the verified capacity; do not encode the currently unverified 65-element assumption as a proven invariant.

### Simplify control flow and improve diagnostics

**Locations:** `src/lib.rs:34–43`, `156–162`, `533–536`, `565–577`.

```rust
if let Some(addresses) = BASE_ADDRESSES.get().copied() {
    return Ok(addresses);
}

// Call unit-returning functions directly.
get_screen_transform_function();

// Use a tail expression at the end of find_base_addresses.
Ok(base_addresses)
```

Use contextual error variants such as `#[error("failed to read /proc/self/maps")] ReadMaps(#[source] std::io::Error)`. Rename `ConverStringToUsize` to `InvalidMapAddress`, and replace `SplitNone`'s confusing text with a malformed-range diagnostic. `AddressNotFound { name: &'static str }` avoids the error-path allocation when all names are literals. Use `Cow<'static, str>` only if both dynamic and static names are actually needed.

Use Rust C-string literals such as `c"SDL_GetRelativeMouseState".as_ptr()` instead of manually NUL-terminated bytes. Document exported function safety requirements, including valid writable SDL outputs and engine callback phase/thread requirements. Internal FFI declarations can use `pub(crate)` or `pub(super)` to express scope; because `goldsrc_entity_types` is a private module, these declarations are not currently an externally reachable Rust API. Keep ABI layout fields simple rather than introducing builders for raw C structs.

There is no async runtime or spawned-thread code to audit. The concurrency concern is foreign-thread access to cached addresses and engine state, not Tokio primitives. `/proc/self/maps` reads and dynamic-loader lookups are synchronous; failed initialization currently repeats this work on a hot input path.

## Validation and limitations

- `cargo check --offline`: passed on the x86_64 host with Rust 1.98.0.
- `cargo check --offline --target i686-unknown-linux-gnu`: passed.
- `cargo clippy --offline -- -D warnings`: failed with 14 diagnostics: manual C-string construction, two missing safety docs, unit-value bindings, a single-pattern match, and a needless return.
- `cargo fmt --check`: failed with formatting differences in both Rust files.
- No source changes were made. Snippets are proposed refactors, not applied or separately compiled patches.
- No live-engine execution, callback-race reproduction, exact binary layout verification, or linking/load test was performed. Compiler checks do not establish FFI soundness. Resolve the high-risk initialization/ABI/threading findings before treating the binding as production-safe.
