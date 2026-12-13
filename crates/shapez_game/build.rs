//! Icône de l'exécutable Windows : le logo de `branding/` est intégré au `.exe` comme
//! ressource, pour l'Explorateur et la barre des tâches. Il faut pour cela `rc.exe`
//! (MSVC) ou `windres` (MinGW, fourni avec `gcc-mingw-w64`). S'ils manquent, la
//! compilation continue sans icône plutôt que d'échouer.

fn main() {
    const ICON: &str = "../../branding/logo.ico";
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(ICON);
    if let Err(error) = resource.compile() {
        println!("cargo:warning=icône de l'exécutable non intégrée ({error})");
    }
}
