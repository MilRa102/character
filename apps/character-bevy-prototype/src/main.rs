#![expect(
    unsafe_code,
    reason = "The Wayland raw handles must be borrowed to provide SCTK's surface to Bevy."
)]

use std::{
    path::{Path, PathBuf},
    ptr::NonNull,
};

use anyhow::{Context, Result};
use bevy::{
    app::{App, PluginGroup, PluginsState, TerminalCtrlCHandlerPlugin},
    asset::{AssetId, AssetPlugin, Handle, LoadState, RecursiveDependencyLoadState},
    color::Color,
    core_pipeline::tonemapping::Tonemapping,
    gltf::Gltf,
    log::info,
    pbr::StandardMaterial,
    prelude::{
        AmbientLight, AssetServer, Assets, Camera3d, ClearColor, Commands, Component, Cuboid,
        DefaultPlugins, DirectionalLight, Entity, Has, Mesh, Mesh3d, MeshMaterial3d, On, Query,
        Res, ResMut, Resource, Time, Transform, Update, Vec3, Window, With, default,
    },
    render::{
        RenderPlugin,
        pipelined_rendering::PipelinedRenderingPlugin,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    tasks::tick_global_task_pools_on_main_thread,
    window::{
        CompositeAlphaMode, ExitCondition, PrimaryWindow, RawHandleWrapper, RawHandleWrapperHolder,
        WindowPlugin, WindowWrapper,
    },
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};
use bevy_vrm1::prelude::{Initialized, VrmExtensions, VrmHandle, VrmPlugin};
use clap::{Parser, ValueEnum};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle, WindowHandle,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_output, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
};
use wayland_client::{
    Connection, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_output, wl_surface},
};

const WIDTH: u32 = 480;
const HEIGHT: u32 = 360;

#[derive(Parser)]
#[command(about = "Experimental Bevy renderer on a Wayland layer-shell surface")]
struct Arguments {
    /// Path to a VRM 1.0 model.
    #[arg(long, value_name = "FILE")]
    vrm: Option<PathBuf>,

    /// Path to a binary glTF model. Without a model, display the test cube.
    #[arg(long, value_name = "FILE", conflicts_with = "vrm")]
    glb: Option<PathBuf>,

    /// Camera angle for the GLB model.
    #[arg(long, value_enum, default_value_t = ViewAngle::Front, requires = "glb")]
    view: ViewAngle,

    /// Save a screenshot of the GLB surface and exit.
    #[arg(long, value_name = "PNG", requires = "glb")]
    capture: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Resource, ValueEnum)]
enum ViewAngle {
    #[default]
    Front,
    ThreeQuarter,
    Profile,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModelFormat {
    Vrm,
    Glb,
}

impl ModelFormat {
    fn label(self) -> &'static str {
        match self {
            Self::Vrm => "VRM",
            Self::Glb => "GLB",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Vrm => "vrm",
            Self::Glb => "glb",
        }
    }
}

#[derive(Resource)]
struct Model {
    format: ModelFormat,
    path: PathBuf,
    asset_root: String,
    asset_name: PathBuf,
}

impl Model {
    fn new(path: &Path, format: ModelFormat) -> Result<Self> {
        let label = format.label();
        let extension = format.extension();
        let path = path
            .canonicalize()
            .with_context(|| format!("open {label} model {}", path.display()))?;
        anyhow::ensure!(
            path.is_file(),
            "{label} model is not a file: {}",
            path.display()
        );
        anyhow::ensure!(
            path.extension()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(extension)),
            "{label} model must have a .{extension} extension: {}",
            path.display()
        );
        let asset_root = path
            .parent()
            .and_then(Path::to_str)
            .with_context(|| format!("{label} model directory must be a UTF-8 path"))?
            .to_owned();
        let asset_name = PathBuf::from(
            path.file_name()
                .with_context(|| format!("{label} model has no filename"))?,
        );
        Ok(Self {
            format,
            path,
            asset_root,
            asset_name,
        })
    }
}

#[derive(Resource, Default)]
struct ModelStatus {
    validated: bool,
    reported: bool,
    failure: Option<String>,
}

#[derive(Resource, Default)]
struct CaptureStatus {
    path: Option<PathBuf>,
    requested: bool,
    result: Option<Result<(), String>>,
}

fn main() -> Result<()> {
    let arguments = Arguments::parse();
    let model = arguments
        .vrm
        .as_deref()
        .map(|path| Model::new(path, ModelFormat::Vrm))
        .or_else(|| {
            arguments
                .glb
                .as_deref()
                .map(|path| Model::new(path, ModelFormat::Glb))
        })
        .transpose()?;
    let connection = Connection::connect_to_env().context("connect to Wayland compositor")?;
    let (globals, mut event_queue) =
        registry_queue_init(&connection).context("initialize Wayland registry")?;
    let queue_handle = event_queue.handle();

    let compositor =
        CompositorState::bind(&globals, &queue_handle).context("bind wl_compositor")?;
    let layer_shell = LayerShell::bind(&globals, &queue_handle).context("bind wlr-layer-shell")?;
    let surface = compositor.create_surface(&queue_handle);
    let layer = layer_shell.create_layer_surface(
        &queue_handle,
        surface,
        Layer::Top,
        Some("character-bevy-prototype"),
        None,
    );
    layer.set_anchor(Anchor::TOP);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.set_exclusive_zone(0);
    layer.set_size(WIDTH, HEIGHT);
    let input_region = Region::new(&compositor).context("create Wayland input region")?;
    layer.set_input_region(Some(input_region.wl_region()));
    drop(input_region);
    layer.commit();

    let mut app = create_bevy_app(
        &connection,
        layer.clone(),
        model,
        arguments.view,
        arguments.capture,
    )?;
    while app.plugins_state() == PluginsState::Adding {
        tick_global_task_pools_on_main_thread();
        std::thread::yield_now();
    }
    app.finish();
    app.cleanup();

    let mut state = Prototype {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &queue_handle),
        app,
        layer,
        exit: false,
        failure: None,
        width: WIDTH,
        height: HEIGHT,
    };

    while !state.exit {
        event_queue
            .blocking_dispatch(&mut state)
            .context("dispatch Wayland events")?;
    }

    if let Some(failure) = state.failure.take() {
        anyhow::bail!("{failure}");
    }
    Ok(())
}

fn create_bevy_app(
    connection: &Connection,
    layer: LayerSurface,
    model: Option<Model>,
    view: ViewAngle,
    capture: Option<PathBuf>,
) -> Result<App> {
    let mut app = App::new();
    app.add_plugins(WindowPlugin {
        primary_window: Some(Window {
            resolution: (WIDTH, HEIGHT).into(),
            transparent: true,
            composite_alpha_mode: CompositeAlphaMode::PreMultiplied,
            decorations: false,
            ..default()
        }),
        exit_condition: ExitCondition::DontExit,
        ..default()
    });

    let window_entity = {
        let world = app.world_mut();
        world
            .query_filtered::<bevy::prelude::Entity, With<PrimaryWindow>>()
            .single(world)
            .context("Bevy did not create its primary window entity")?
    };
    let wrapper = WindowWrapper::new(LayerWindow {
        connection: connection.clone(),
        layer,
    });
    let raw_handles = RawHandleWrapper::new(&wrapper).context("create Bevy Wayland handles")?;
    let holder = app
        .world()
        .get::<RawHandleWrapperHolder>(window_entity)
        .context("primary window has no raw handle holder")?
        .clone();
    *holder
        .0
        .lock()
        .map_err(|_| anyhow::anyhow!("primary window handle lock is poisoned"))? =
        Some(raw_handles.clone());
    app.world_mut()
        .entity_mut(window_entity)
        .insert(raw_handles);

    let asset_plugin = AssetPlugin {
        file_path: model.as_ref().map_or_else(
            || AssetPlugin::default().file_path,
            |model| model.asset_root.clone(),
        ),
        ..default()
    };
    app.add_plugins(
        DefaultPlugins
            .build()
            .disable::<WindowPlugin>()
            .disable::<PipelinedRenderingPlugin>()
            .disable::<TerminalCtrlCHandlerPlugin>()
            .set(asset_plugin)
            .set(RenderPlugin {
                // The manual event loop can exit while asynchronous compilation is using the GPU.
                synchronous_pipeline_compilation: true,
                ..default()
            }),
    );
    app.add_plugins(VrmPlugin);
    if let Some(model) = model {
        app.insert_resource(model);
    }
    app.insert_resource(view);
    app.insert_resource(CaptureStatus {
        path: capture,
        ..default()
    });

    app.insert_resource(ClearColor(Color::srgba(0.0, 0.0, 0.0, 0.0)));
    app.init_resource::<ModelStatus>();
    app.add_systems(bevy::app::Startup, setup_scene);
    app.add_systems(
        Update,
        (
            rotate_cube,
            report_vrm_status,
            report_glb_status,
            capture_glb,
        ),
    );

    Ok(app)
}

#[derive(Clone)]
struct LayerWindow {
    connection: Connection,
    layer: LayerSurface,
}

impl HasWindowHandle for LayerWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let surface = NonNull::new(self.layer.wl_surface().id().as_ptr() as *mut _)
            .ok_or(HandleError::Unavailable)?;
        let raw_handle = RawWindowHandle::Wayland(WaylandWindowHandle::new(surface));
        // The wrapper retains the Wayland surface and connection until rendering has stopped.
        Ok(unsafe { WindowHandle::borrow_raw(raw_handle) })
    }
}

impl HasDisplayHandle for LayerWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let display = NonNull::new(self.connection.backend().display_ptr() as *mut _)
            .ok_or(HandleError::Unavailable)?;
        let raw_handle = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display));
        // The wrapper retains the connection for the entire lifetime of the borrowed handle.
        Ok(unsafe { DisplayHandle::borrow_raw(raw_handle) })
    }
}

#[derive(Component)]
struct RotatingCube;

#[derive(Component)]
struct GlbHandle(Handle<Gltf>);

fn setup_scene(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    model: Option<Res<Model>>,
    view: Res<ViewAngle>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let is_glb = model
        .as_deref()
        .is_some_and(|model| model.format == ModelFormat::Glb);
    let (camera_position, camera_target) = if is_glb {
        let target = Vec3::new(0.3, 1.0, 0.0);
        let offset = match *view {
            ViewAngle::Front => Vec3::new(0.0, 0.0, 3.1),
            ViewAngle::ThreeQuarter => Vec3::new(1.55, 0.0, 2.9),
            ViewAngle::Profile => Vec3::new(-4.2, 0.0, 1.2),
        };
        (target + offset, target)
    } else {
        match model.as_deref().map(|model| model.format) {
            Some(ModelFormat::Vrm) => (Vec3::new(0.0, 1.1, 2.7), Vec3::new(0.0, 1.0, 0.0)),
            _ => (Vec3::new(0.0, 0.0, 3.5), Vec3::ZERO),
        }
    };
    commands.spawn((
        Camera3d::default(),
        Tonemapping::AcesFitted,
        AmbientLight {
            color: Color::WHITE,
            brightness: 250.0,
            ..default()
        },
        Transform::from_translation(camera_position).looking_at(camera_target, Vec3::Y),
    ));
    if let Some(model) = model {
        info!(
            "Loading {} model: {}",
            model.format.label(),
            model.path.display()
        );
        let handle = asset_server.load(model.asset_name.clone());
        match model.format {
            ModelFormat::Vrm => {
                commands.spawn(VrmHandle(handle));
            }
            ModelFormat::Glb => {
                commands.spawn(GlbHandle(handle));
            }
        }
    } else {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(1.3, 1.3, 1.3))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgb(0.25, 0.75, 0.95),
                metallic: 0.25,
                perceptual_roughness: 0.3,
                ..default()
            })),
            RotatingCube,
        ));
    }
    commands.spawn((
        DirectionalLight {
            illuminance: 4_000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_rotation(bevy::prelude::Quat::from_euler(
            bevy::prelude::EulerRot::XYZ,
            -0.8,
            -0.5,
            0.0,
        )),
    ));
}

fn rotate_cube(time: Res<Time>, mut cubes: Query<&mut Transform, With<RotatingCube>>) {
    for mut transform in &mut cubes {
        transform.rotate_y(time.delta_secs() * 0.7);
        transform.rotate_x(time.delta_secs() * 0.2);
    }
}

fn validate_vrm_gltf(gltf: &Gltf) -> Result<()> {
    anyhow::ensure!(
        gltf.source
            .as_ref()
            .and_then(|source| source.extensions())
            .is_some_and(|extensions| extensions.contains_key("VRMC_vrm")),
        "not a valid VRM 1.0 model: missing VRMC_vrm extension"
    );
    let extensions = VrmExtensions::from_gltf(gltf).context("invalid VRMC_vrm extension")?;
    anyhow::ensure!(
        extensions.vrmc_vrm.spec_version == "1.0",
        "unsupported VRM version {}; expected 1.0",
        extensions.vrmc_vrm.spec_version
    );
    anyhow::ensure!(!gltf.scenes.is_empty(), "VRM model has no scene");
    Ok(())
}

fn report_vrm_status(
    model: Option<Res<Model>>,
    asset_server: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    models: Query<(&VrmHandle, Has<Initialized>)>,
    mut status: ResMut<ModelStatus>,
) {
    let Some(model) = model else { return };
    if model.format != ModelFormat::Vrm || status.failure.is_some() {
        return;
    }
    for (handle, initialized) in &models {
        let asset_id = handle.0.id();
        if let Some(error) = model_load_error(&asset_server, asset_id, &model) {
            status.failure = Some(error);
            return;
        }
        if status.reported {
            continue;
        }
        if !status.validated
            && let Some(gltf) = gltfs.get(&handle.0)
        {
            if let Err(error) = validate_vrm_gltf(gltf) {
                status.failure = Some(format!("{}: {error:#}", model.path.display()));
                return;
            }
            status.validated = true;
        }
        if status.validated && initialized {
            info!("VRM 1.0 initialized: {}", model.path.display());
            status.reported = true;
        }
    }
}

fn model_load_error(
    asset_server: &AssetServer,
    asset_id: AssetId<Gltf>,
    model: &Model,
) -> Option<String> {
    if let LoadState::Failed(error) = asset_server.load_state(asset_id) {
        return Some(format!("failed to load {}: {error}", model.path.display()));
    }
    if let RecursiveDependencyLoadState::Failed(error) =
        asset_server.recursive_dependency_load_state(asset_id)
    {
        return Some(format!(
            "failed to load a dependency of {}: {error}",
            model.path.display()
        ));
    }
    None
}

fn glb_scene(gltf: &Gltf) -> Option<&Handle<WorldAsset>> {
    gltf.default_scene.as_ref().or_else(|| gltf.scenes.first())
}

fn report_glb_status(
    mut commands: Commands,
    model: Option<Res<Model>>,
    asset_server: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    spawner: Res<WorldInstanceSpawner>,
    models: Query<(
        Entity,
        &GlbHandle,
        Has<WorldAssetRoot>,
        Option<&WorldInstance>,
    )>,
    mut status: ResMut<ModelStatus>,
) {
    let Some(model) = model else { return };
    if model.format != ModelFormat::Glb || status.failure.is_some() {
        return;
    }
    for (entity, handle, has_root, instance) in &models {
        if let Some(error) = model_load_error(&asset_server, handle.0.id(), &model) {
            status.failure = Some(error);
            return;
        }
        if status.reported {
            continue;
        }
        if has_root {
            if instance.is_some_and(|instance| spawner.instance_is_ready(**instance)) {
                info!("GLB scene initialized: {}", model.path.display());
                status.reported = true;
            }
            continue;
        }
        if let Some(gltf) = gltfs.get(&handle.0) {
            let Some(scene) = glb_scene(gltf) else {
                status.failure = Some(format!("GLB model has no scene: {}", model.path.display()));
                return;
            };
            commands
                .entity(entity)
                .insert(WorldAssetRoot(scene.clone()));
        }
    }
}

fn capture_glb(
    mut commands: Commands,
    status: Res<ModelStatus>,
    mut capture: ResMut<CaptureStatus>,
) {
    let Some(path) = capture.path.clone() else {
        return;
    };
    if !status.reported || capture.requested || capture.result.is_some() {
        return;
    }

    capture.requested = true;
    commands.spawn(Screenshot::primary_window()).observe(
        move |captured: On<ScreenshotCaptured>, mut capture: ResMut<CaptureStatus>| {
            capture.result = Some(
                captured
                    .image
                    .clone()
                    .try_into_dynamic()
                    .map_err(|error| error.to_string())
                    .and_then(|image| image.save(&path).map_err(|error| error.to_string())),
            );
        },
    );
}

struct Prototype {
    registry_state: RegistryState,
    output_state: OutputState,
    app: App,
    layer: LayerSurface,
    exit: bool,
    failure: Option<String>,
    width: u32,
    height: u32,
}

impl CompositorHandler for Prototype {
    fn scale_factor_changed(
        &mut self,
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_factor: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _connection: &Connection,
        queue_handle: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        if surface == self.layer.wl_surface() {
            self.render(queue_handle);
        }
    }

    fn surface_enter(
        &mut self,
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        if surface == self.layer.wl_surface() {
            if let Some(name) = self.output_state.info(output).and_then(|info| info.name) {
                info!("Layer surface is on output: {name}");
            } else {
                info!("Layer surface entered an output (name unavailable)");
            }
        }
    }

    fn surface_leave(
        &mut self,
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Prototype {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }
}

impl LayerShellHandler for Prototype {
    fn closed(
        &mut self,
        _connection: &Connection,
        _queue_handle: &QueueHandle<Self>,
        _layer: &LayerSurface,
    ) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _connection: &Connection,
        queue_handle: &QueueHandle<Self>,
        _layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        if configure.new_size.0 != 0 && configure.new_size.1 != 0 {
            self.width = configure.new_size.0;
            self.height = configure.new_size.1;
            let window_entity = {
                let world = self.app.world_mut();
                world
                    .query_filtered::<bevy::prelude::Entity, With<PrimaryWindow>>()
                    .single(world)
                    .expect("primary window exists")
            };
            if let Some(mut window) = self.app.world_mut().get_mut::<Window>(window_entity) {
                window
                    .resolution
                    .set_physical_resolution(self.width, self.height);
            }
        }
        self.render(queue_handle);
    }
}

impl Prototype {
    fn render(&mut self, queue_handle: &QueueHandle<Self>) {
        self.layer
            .wl_surface()
            .frame(queue_handle, self.layer.wl_surface().clone());
        self.app.update();
        if let Some(failure) = self
            .app
            .world_mut()
            .resource_mut::<ModelStatus>()
            .failure
            .take()
        {
            self.failure = Some(failure);
            self.exit = true;
        }
        if let Some(result) = self
            .app
            .world_mut()
            .resource_mut::<CaptureStatus>()
            .result
            .take()
        {
            match result {
                Ok(()) => info!("Saved own surface screenshot"),
                Err(error) => {
                    self.failure = Some(format!("failed to save screenshot: {error}"));
                }
            }
            self.exit = true;
        }
    }
}

delegate_compositor!(Prototype);
delegate_output!(Prototype);
delegate_layer!(Prototype);
delegate_registry!(Prototype);

impl ProvidesRegistryState for Prototype {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }

    registry_handlers![OutputState];
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::AssetPath;
    use std::fs;

    fn gltf_with_extension(extension: &str, version: &str, has_scene: bool) -> Gltf {
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"extensions":{{"{extension}":{{"specVersion":"{version}","humanoid":{{"humanBones":{{}}}}}}}}}}"#
        );
        Gltf {
            scenes: if has_scene {
                vec![default()]
            } else {
                Vec::new()
            },
            named_scenes: default(),
            meshes: Vec::new(),
            named_meshes: default(),
            materials: Vec::new(),
            named_materials: default(),
            nodes: Vec::new(),
            named_nodes: default(),
            skins: Vec::new(),
            named_skins: default(),
            default_scene: None,
            animations: Vec::new(),
            named_animations: default(),
            source: Some(gltf::Gltf::from_slice(json.as_bytes()).expect("test glTF")),
        }
    }

    #[test]
    fn model_path_preserves_hash_and_accepts_uppercase_extension() {
        let dir = tempfile::tempdir().expect("create test directory");
        let path = dir.path().join("model#demo.VRM");
        fs::write(&path, []).expect("create test file");

        let model = Model::new(&path, ModelFormat::Vrm).expect("valid model path");
        assert_eq!(model.path, path.canonicalize().expect("canonical path"));
        let asset_path: AssetPath = model.asset_name.into();
        assert_eq!(asset_path.path(), Path::new("model#demo.VRM"));
        assert!(asset_path.label().is_none());
    }

    #[test]
    fn model_path_rejects_missing_files_wrong_extensions_and_directories() {
        let dir = tempfile::tempdir().expect("create test directory");
        assert!(Model::new(&dir.path().join("missing.vrm"), ModelFormat::Vrm).is_err());

        let wrong_extension = dir.path().join("model.txt");
        fs::write(&wrong_extension, []).expect("create test file");
        let error = Model::new(&wrong_extension, ModelFormat::Vrm)
            .err()
            .expect("invalid file");
        assert!(error.to_string().contains(".vrm extension"));

        let directory = dir.path().join("directory.vrm");
        fs::create_dir(&directory).expect("create test directory");
        let error = Model::new(&directory, ModelFormat::Vrm)
            .err()
            .expect("directory is not a file");
        assert!(error.to_string().contains("not a file"));
    }

    #[test]
    fn glb_paths_are_validated_and_model_options_conflict() {
        let dir = tempfile::tempdir().expect("create test directory");
        let path = dir.path().join("model.GLB");
        fs::write(&path, []).expect("create test file");
        assert!(Model::new(&path, ModelFormat::Glb).is_ok());
        assert!(Model::new(&path, ModelFormat::Vrm).is_err());
        assert!(
            Arguments::try_parse_from(["prototype", "--vrm", "a.vrm", "--glb", "b.glb"]).is_err()
        );
    }

    #[test]
    fn glb_view_and_surface_capture_options_are_validated() {
        let arguments = Arguments::try_parse_from([
            "prototype",
            "--glb",
            "fen.glb",
            "--view",
            "three-quarter",
            "--capture",
            "fen.png",
        ])
        .expect("valid GLB view and capture");
        assert_eq!(arguments.view, ViewAngle::ThreeQuarter);
        assert_eq!(arguments.capture.as_deref(), Some(Path::new("fen.png")));

        assert!(
            Arguments::try_parse_from(["prototype", "--view", "profile"]).is_err(),
            "view is only meaningful with a GLB"
        );
        assert!(
            Arguments::try_parse_from(["prototype", "--capture", "fen.png"]).is_err(),
            "capture requires a GLB"
        );
    }

    #[test]
    fn glb_scene_prefers_default_then_first_and_rejects_empty() {
        let mut gltf = gltf_with_extension("VRMC_vrm", "1.0", true);
        assert!(std::ptr::eq(
            glb_scene(&gltf).expect("first scene"),
            &gltf.scenes[0]
        ));

        gltf.default_scene = Some(default());
        assert!(std::ptr::eq(
            glb_scene(&gltf).expect("default scene"),
            gltf.default_scene.as_ref().expect("default scene handle")
        ));

        gltf.default_scene = None;
        gltf.scenes.clear();
        assert!(glb_scene(&gltf).is_none());
    }

    #[test]
    fn fen_blockout_is_a_valid_self_contained_model_with_editable_parts() {
        let model = gltf::Gltf::from_slice(include_bytes!("../assets/fen-blockout.glb"))
            .expect("parse the Fen GLB");
        let blob = model.blob.as_deref().expect("embedded geometry");
        assert!(model.default_scene().is_some());
        assert_eq!(model.scenes().count(), 1);
        assert_eq!(model.animations().count(), 0);

        for expected in [
            "Fen",
            "head",
            "left_ear",
            "right_ear",
            "left_eye",
            "right_eye",
            "body",
            "chest_fur",
            "tail",
            "forehead_star",
        ] {
            assert!(
                model.nodes().any(|node| node.name() == Some(expected)),
                "missing editable part {expected}"
            );
        }

        for mesh in model.meshes() {
            for primitive in mesh.primitives() {
                let reader = primitive.reader(|buffer| match buffer.source() {
                    gltf::buffer::Source::Bin => Some(blob),
                    gltf::buffer::Source::Uri(_) => None,
                });
                let positions: Vec<_> = reader.read_positions().expect("positions").collect();
                let normals: Vec<_> = reader.read_normals().expect("normals").collect();
                assert!(!positions.is_empty());
                assert_eq!(positions.len(), normals.len());
                assert!(
                    positions
                        .iter()
                        .flatten()
                        .chain(normals.iter().flatten())
                        .all(|value| value.is_finite())
                );
                let indices: Vec<_> = reader.read_indices().expect("indices").into_u32().collect();
                assert_eq!(indices.len() % 3, 0);
                assert!(
                    indices
                        .iter()
                        .all(|index| (*index as usize) < positions.len())
                );
            }
        }
    }

    #[test]
    fn vrm_validation_requires_model_extension_version_and_scene() {
        assert!(validate_vrm_gltf(&gltf_with_extension("VRMC_vrm", "1.0", true)).is_ok());

        let animation = gltf_with_extension("VRMC_vrm_animation", "1.0", true);
        assert!(
            validate_vrm_gltf(&animation)
                .expect_err("animation is not a model")
                .to_string()
                .contains("missing VRMC_vrm")
        );

        let old_version = gltf_with_extension("VRMC_vrm", "0.0", true);
        assert!(
            validate_vrm_gltf(&old_version)
                .expect_err("old VRM version")
                .to_string()
                .contains("unsupported VRM version 0.0")
        );

        let no_scene = gltf_with_extension("VRMC_vrm", "1.0", false);
        assert!(
            validate_vrm_gltf(&no_scene)
                .expect_err("model has no scene")
                .to_string()
                .contains("no scene")
        );
    }
}
