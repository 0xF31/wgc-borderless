fn main() {
    let mut res = tauri_winres::WindowsResource::new();
    res.set("ProductName", "WGC Borderless Win10");
    res.set("FileDescription", "WGC Borderless Win10 hook module");
    res.set("InternalName", "wgc_border_hook.dll");
    res.set("OriginalFilename", "wgc_border_hook.dll");
    res.set("CompanyName", "WGC Borderless Win10");
    res.set("LegalCopyright", "MIT License, Copyright (c) 2026 Lucas Miranda");
    res.set("FileVersion", "1.0.0.0");
    res.set("ProductVersion", "1.0.0.0");
    res.compile().expect("failed to compile DLL version resource");
}
