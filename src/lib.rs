use ctor::ctor;

#[unsafe(no_mangle)]
pub extern "C" fn HelloCS() {
    eprintln!("Hello Counter Strike 1.6")
}

#[ctor(unsafe)]
fn on_library_load() {
    HelloCS();
}