//! Paprasta 3MF peržiūra: kairys mygtukas suka, dešinys stumdo, ratukas artina, Esc uždaro.
#![windows_subsystem = "windows"]
mod model;

use model::{bounds, Scene};
use std::{collections::HashMap, fs::File, path::PathBuf};
use three_d::core::*;
use three_d::{SurfaceSettings, WindowedContext};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Event, MouseButton, MouseScrollDelta, VirtualKeyCode, WindowEvent};
use winit::event_loop::EventLoop;
use winit::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
use winit::window::{Icon, WindowBuilder};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const FOV: f32 = 35.0;
const VERTEX: &str = "
uniform mat4 view_model; uniform mat4 projection;
in vec3 position; out vec3 pos;
void main() { vec4 p = view_model * vec4(position, 1.0); pos = p.xyz; gl_Position = projection * p; }";
// Normalė skaičiuojama iš gretimų pikselių, todėl jos nereikia laikyti atmintyje.
const FRAGMENT: &str = "
uniform vec3 color; in vec3 pos; out vec4 result;
void main() {
    vec3 n = normalize(cross(dFdx(pos), dFdy(pos)));
    float light = 0.38 + 0.62 * max(dot(n, normalize(vec3(0.35, 0.55, 0.8))), 0.0);
    result = vec4((0.07 + 0.93 * color) * light, 1.0);
}";

struct Camera {
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
}

impl Camera {
    /// Dešinės, viršaus ir atgal (nuo objekto į kamerą) kryptys.
    fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let ((sy, cy), (sp, cp)) = (self.yaw.sin_cos(), self.pitch.sin_cos());
        let right = vec3(cy, sy, 0.0);
        let back = vec3(sy * cp, -cy * cp, sp);
        (right, back.cross(right), back)
    }

    /// Mažiausias atstumas, iš kurio telpa visos ribų dėžės kampai.
    fn fit(&mut self, half: Vec3, aspect: f32) {
        let (right, up, back) = self.axes();
        let ty = degrees(FOV / 2.0).tan();
        self.distance = (0..8)
            .map(|i| {
                let s = |bit| if i & bit == 0 { -1.0 } else { 1.0 };
                let p = vec3(half.x * s(1), half.y * s(2), half.z * s(4));
                p.dot(back) + (p.dot(right).abs() / (ty * aspect)).max(p.dot(up).abs() / ty)
            })
            .fold(0.0, f32::max)
            * 1.08;
    }
}

struct Draw {
    mesh: usize,
    indices: std::rc::Rc<ElementBuffer<u32>>,
    transform: Mat4,
    color: Vec3,
}

fn main() {
    if let Err(e) = run() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("3MF")
            .set_description(format!("Nepavyko atidaryti failo.\n\n{e}"))
            .show();
    }
}

fn run() -> Res<()> {
    let picked = std::env::args_os().nth(1).map(PathBuf::from);
    let Some(path) = picked.or_else(|| rfd::FileDialog::new().add_filter("3MF", &["3mf"]).pick_file()) else {
        return Ok(());
    };
    let scene = Scene::load(File::open(&path)?)?;
    let (min, max) = bounds(&scene);
    let center = (min + max) * 0.5;
    let radius = ((max - min).magnitude() * 0.5).max(1e-3);

    // Langas be rėmelio, 80 % ekrano, centre; rodomas tik nupiešus pirmą kadrą.
    let event_loop = EventLoop::new();
    let monitor = event_loop.primary_monitor().or_else(|| event_loop.available_monitors().next());
    let monitor = monitor.ok_or("nerastas ekranas")?;
    let (screen, origin) = (monitor.size(), monitor.position());
    let mut size = PhysicalSize::new(screen.width * 4 / 5, screen.height * 4 / 5);
    let icon = Icon::from_resource(1, None).ok(); // į .exe ją įdeda build.ps1
    let window = WindowBuilder::new()
        .with_window_icon(icon.clone())
        .with_taskbar_icon(icon)
        .with_title(path.file_name().unwrap_or_default().to_string_lossy())
        .with_decorations(false)
        .with_resizable(false)
        .with_drag_and_drop(false)
        .with_visible(false)
        .with_inner_size(size)
        .with_position(PhysicalPosition::new(
            origin.x + (screen.width - size.width) as i32 / 2,
            origin.y + (screen.height - size.height) as i32 / 2,
        ))
        .build(&event_loop)?;
    let settings = SurfaceSettings { multisamples: 4, ..Default::default() }; // kraštų glotninimas
    let gl = WindowedContext::from_winit_window(&window, settings)
        .or_else(|_| WindowedContext::from_winit_window(&window, SurfaceSettings { multisamples: 0, ..settings }))?;
    let program = Program::from_source(&gl, VERTEX, FRAGMENT)?;

    // Tas pats tinklelis į vaizdo plokštę įkeliamas vieną kartą, kad ir kiek kopijų būtų.
    let mut meshes = Vec::new();
    let mut loaded = HashMap::new();
    let mut draws = Vec::new();
    for i in &scene.instances {
        let (mesh, groups) = loaded.entry(&i.key).or_insert_with(|| {
            let object = &scene.objects[&i.key];
            meshes.push(VertexBuffer::new_with_data(&gl, &object.verts));
            let groups: Vec<_> = object
                .groups
                .iter()
                .map(|(c, g)| (*c, std::rc::Rc::new(ElementBuffer::new_with_data(&gl, g))))
                .collect();
            (meshes.len() - 1, groups)
        });
        for (color, indices) in groups.iter() {
            let [r, g, b] = scene.rgb(*color, i.color).map(|c| c as f32 / 255.0);
            draws.push(Draw { mesh: *mesh, indices: indices.clone(), transform: i.transform, color: vec3(r, g, b) });
        }
    }
    drop(loaded);
    drop(scene);

    let mut camera = Camera { target: center, distance: 1.0, yaw: 0.45, pitch: 0.6 };
    camera.fit((max - min) * 0.5, size.width as f32 / size.height as f32);

    let render = move |camera: &Camera, size: PhysicalSize<u32>| -> Res<()> {
        let (_, up, back) = camera.axes();
        let eye = camera.target + back * camera.distance;
        let view = Mat4::look_at_rh(Point3::from_vec(eye), Point3::from_vec(camera.target), up);
        let far = (eye - center).magnitude() + radius * 1.1;
        let near = (camera.distance * 0.02).min(far * 0.5);
        let projection = perspective(degrees(FOV), size.width as f32 / size.height as f32, near, far);
        RenderTarget::screen(&gl, size.width, size.height)
            .clear(ClearState::color_and_depth(0.20, 0.22, 0.25, 1.0, 1.0))
            .write(|| {
                for d in &draws {
                    program.use_uniform("projection", projection);
                    program.use_uniform("view_model", view * d.transform);
                    program.use_uniform("color", d.color);
                    program.use_vertex_attribute("position", &meshes[d.mesh]);
                    let viewport = Viewport::new_at_origo(size.width, size.height);
                    program.draw_elements(RenderStates::default(), viewport, &d.indices);
                }
                Ok::<(), CoreError>(())
            })?;
        gl.swap_buffers()?;
        Ok(())
    };
    render(&camera, size)?;
    window.set_visible(true);
    window.focus_window();

    let mut cursor = PhysicalPosition::new(0.0, 0.0);
    let (mut rotating, mut panning) = (false, false);
    event_loop.run(move |event, _, flow| {
        // Tarp įvykių programa miega: nejudinant CPU ir GPU nenaudojami.
        flow.set_wait();
        match event {
            Event::RedrawRequested(_) => {
                if size.width > 0 && size.height > 0 && render(&camera, size).is_err() {
                    flow.set_exit();
                }
            }
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => flow.set_exit(),
                WindowEvent::KeyboardInput { input, .. } if input.virtual_keycode == Some(VirtualKeyCode::Escape) => {
                    flow.set_exit()
                }
                WindowEvent::Resized(new) => {
                    size = new;
                    window.request_redraw();
                }
                WindowEvent::Focused(false) => (rotating, panning) = (false, false),
                WindowEvent::MouseInput { state, button, .. } => {
                    let pressed = state == ElementState::Pressed;
                    match button {
                        MouseButton::Left => rotating = pressed,
                        MouseButton::Right => panning = pressed,
                        _ => {}
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let (dx, dy) = ((position.x - cursor.x) as f32, (position.y - cursor.y) as f32);
                    cursor = position;
                    if panning {
                        let (right, up, _) = camera.axes();
                        let scale = 2.0 * camera.distance * degrees(FOV / 2.0).tan() / size.height.max(1) as f32;
                        camera.target += (up * dy - right * dx) * scale;
                    } else if rotating {
                        camera.yaw -= dx * 0.006;
                        camera.pitch = (camera.pitch + dy * 0.006).clamp(-1.55, 1.55);
                    }
                    if panning || rotating {
                        window.request_redraw();
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let steps = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(p) => p.y as f32 / 100.0,
                    };
                    camera.distance = (camera.distance * 0.87f32.powf(steps)).clamp(radius * 0.005, radius * 20.0);
                    window.request_redraw();
                }
                _ => {}
            },
            _ => {}
        }
    })
}
