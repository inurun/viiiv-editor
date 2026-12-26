mod bindings {
    wit_bindgen::generate!({
        path: "../../wit",
        world: "plugin",
        pub_export_macro: true,
        default_bindings_module: "viiiv_plugin",
    });
}

pub use bindings::export;
pub use bindings::exports;
pub use bindings::exports::viiiv::plugin::api::*;
