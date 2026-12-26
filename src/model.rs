//! 3MF skaitymas: geometrija, objektų padėtys ir spalvos. Visa kita ignoruojama.
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Seek};
use three_d::{InnerSpace, Mat4, SquareMatrix, Vec3};
use zip::ZipArchive;

type Res<T> = Result<T, Box<dyn std::error::Error>>;
pub type Rgb = [u8; 3];
/// Vidinio failo kelias ir objekto id jame.
pub type Key = (String, u32);

/// Trikampio spalva: paveldėta iš objekto, gijos numeris (nuo 1) arba tiesioginė RGB.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Color {
    Inherit,
    Filament(usize),
    Rgb(Rgb),
}

#[derive(Default)]
pub struct Object {
    pub verts: Vec<Vec3>,
    /// Trikampių indeksai, sugrupuoti pagal spalvą.
    pub groups: BTreeMap<Color, Vec<u32>>,
    color: Option<Rgb>,
    children: Vec<(Key, Mat4)>,
}

pub struct Instance {
    pub key: Key,
    pub transform: Mat4,
    pub color: Rgb,
}

#[derive(Default)]
struct Part {
    filament: usize,
    hidden: bool,
}

#[derive(Default)]
pub struct Scene {
    pub objects: HashMap<Key, Object>,
    pub instances: Vec<Instance>,
    items: Vec<(Key, Mat4)>,
    filaments: Vec<Rgb>,
    /// Bambu/Orca priskyrimai: (objektas, dalis); dalis 0 reiškia patį objektą.
    parts: HashMap<(u32, u32), Part>,
}

/// Naudojama, kai faile gijų spalvų nėra.
const PALETTE: [Rgb; 6] =
    [[205, 208, 212], [38, 150, 140], [235, 140, 50], [70, 120, 210], [205, 70, 75], [240, 205, 70]];

impl Scene {
    pub fn load(file: impl Read + Seek) -> Res<Scene> {
        let mut zip = ZipArchive::new(file)?;
        let mut scene = Scene::default();
        if let Some(text) = read_text(&mut zip, "Metadata/project_settings.config") {
            scene.filaments = filament_colors(&text);
        }
        if let Some(text) = read_text(&mut zip, "Metadata/model_settings.config") {
            scene.read_parts(&text)?;
        }

        let root = read_text(&mut zip, "_rels/.rels")
            .and_then(|t| root_path(&t))
            .unwrap_or_else(|| "3D/3dmodel.model".into());
        let mut queue = vec![root.clone()];
        let mut done = Vec::new();
        while let Some(path) = queue.pop() {
            if done.contains(&path) {
                continue;
            }
            let entry = zip.by_name(&path).map_err(|e| format!("{path}: {e}"))?;
            scene.read_model(BufReader::with_capacity(1 << 16, entry), &path, &mut queue)?;
            done.push(path);
        }

        for (key, transform) in std::mem::take(&mut scene.items) {
            let id = key.1;
            scene.place(&key, transform, id, 0);
        }
        if scene.instances.is_empty() {
            return Err("faile nėra 3D objektų".into());
        }
        Ok(scene)
    }

    pub fn rgb(&self, color: Color, inherited: Rgb) -> Rgb {
        match color {
            Color::Inherit => inherited,
            Color::Rgb(c) => c,
            Color::Filament(n) => {
                let i = n.max(1) - 1;
                self.filaments.get(i).copied().unwrap_or(PALETTE[i % PALETTE.len()])
            }
        }
    }

    /// Išskleidžia objektų medį į piešiamų tinklelių sąrašą.
    fn place(&mut self, key: &Key, transform: Mat4, root: u32, depth: u32) {
        let Some(object) = self.objects.get(key) else { return };
        let part = self.parts.get(&(root, key.1));
        if depth > 16 || part.is_some_and(|p| p.hidden) {
            return;
        }
        if !object.groups.is_empty() {
            let filament = [part, self.parts.get(&(root, 0))]
                .into_iter()
                .flatten()
                .map(|p| p.filament)
                .find(|f| *f > 0);
            let color = match (filament, object.color) {
                (Some(f), _) => self.rgb(Color::Filament(f), PALETTE[0]),
                (None, Some(c)) => c,
                (None, None) => self.rgb(Color::Filament(1), PALETTE[0]),
            };
            self.instances.push(Instance { key: key.clone(), transform, color });
        }
        for (child, t) in object.children.clone() {
            self.place(&child, transform * t, root, depth + 1);
        }
    }

    fn read_model(&mut self, input: impl BufRead, path: &str, queue: &mut Vec<String>) -> Res<()> {
        let mut xml = Reader::from_reader(input);
        let mut buf = Vec::new();
        let mut colors: HashMap<u32, Vec<Rgb>> = HashMap::new();
        let mut color_group = 0;
        let mut object = Object::default();
        let mut object_id = 0;
        let mut object_pid = None;
        loop {
            buf.clear();
            match xml.read_event_into(&mut buf)? {
                Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                    "vertex" => {
                        let mut v = [0f32; 3];
                        for a in e.attributes().with_checks(false) {
                            let a = a?;
                            let i = match a.key.as_ref() {
                                "x" => 0,
                                "y" => 1,
                                "z" => 2,
                                _ => continue,
                            };
                            v[i] = a.value.trim().parse()?;
                        }
                        object.verts.push(v.into());
                    }
                    "triangle" => {
                        let mut t = [u32::MAX; 3];
                        let (mut pid, mut p1, mut paint) = (object_pid, None, None);
                        for a in e.attributes().with_checks(false) {
                            let a = a?;
                            match a.key.as_ref() {
                                "v1" => t[0] = a.value.parse()?,
                                "v2" => t[1] = a.value.parse()?,
                                "v3" => t[2] = a.value.parse()?,
                                "pid" => pid = Some(a.value.parse()?),
                                "p1" => p1 = Some(a.value.parse::<usize>()?),
                                "paint_color" => paint = Some(a.value),
                                _ => {}
                            }
                        }
                        if t.iter().any(|i| *i as usize >= object.verts.len()) {
                            return Err("neteisingas trikampio indeksas".into());
                        }
                        if let Some(paint) = paint.filter(|p| !p.is_empty()) {
                            let mut code = paint.bytes().rev().map(|c| (c as char).to_digit(16).unwrap_or(0));
                            object.paint(t, &mut code, 0);
                        } else {
                            let rgb = pid.zip(p1).and_then(|(g, i)| colors.get(&g)?.get(i));
                            let color = rgb.map_or(Color::Inherit, |c| Color::Rgb(*c));
                            object.groups.entry(color).or_default().extend(t);
                        }
                    }
                    "object" => {
                        object = Object::default();
                        object_id = number(&e, "id").ok_or("objektas be id")?;
                        object_pid = number(&e, "pid");
                        let index = number(&e, "pindex").unwrap_or(0) as usize;
                        object.color = object_pid.and_then(|g| colors.get(&g)?.get(index)).copied();
                    }
                    name @ ("component" | "item") => {
                        let file = match attr(&e, "path") {
                            Some(p) => p.trim_start_matches('/').to_string(),
                            None => path.to_string(),
                        };
                        let key = (file.clone(), number(&e, "objectid").ok_or("nuoroda be objectid")?);
                        let transform = attr(&e, "transform").map_or(Ok(Mat4::identity()), |t| matrix(&t))?;
                        queue.push(file);
                        if name == "item" {
                            self.items.push((key, transform));
                        } else {
                            object.children.push((key, transform));
                        }
                    }
                    "basematerials" | "colorgroup" => color_group = number(&e, "id").unwrap_or(0),
                    name @ ("base" | "color") => {
                        let value = attr(&e, if name == "base" { "displaycolor" } else { "color" });
                        let rgb = value.and_then(|v| hex(&v)).unwrap_or(PALETTE[0]);
                        colors.entry(color_group).or_default().push(rgb);
                    }
                    _ => {}
                },
                Event::End(e) if e.local_name().as_ref() == "object" => {
                    self.objects.insert((path.to_string(), object_id), std::mem::take(&mut object));
                }
                Event::Eof => return Ok(()),
                _ => {}
            }
        }
    }

    fn read_parts(&mut self, text: &str) -> Res<()> {
        let mut xml = Reader::from_str(text);
        let mut id = (0, 0);
        loop {
            match xml.read_event()? {
                Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                    "object" => id = (number(&e, "id").unwrap_or(0), 0),
                    "part" => {
                        id.1 = number(&e, "id").unwrap_or(0);
                        // Modifikatoriai, atramų blokatoriai ir pan. nėra spausdinami objektai.
                        let hidden = attr(&e, "subtype").is_some_and(|s| s != "normal_part");
                        self.parts.entry(id).or_default().hidden = hidden;
                    }
                    "metadata" if id.0 > 0 && attr(&e, "key").as_deref() == Some("extruder") => {
                        self.parts.entry(id).or_default().filament = number(&e, "value").unwrap_or(0) as usize;
                    }
                    _ => {}
                },
                Event::End(e) => match e.local_name().as_ref() {
                    "object" => id = (0, 0),
                    "part" => id.1 = 0,
                    _ => {}
                },
                Event::Eof => return Ok(()),
                _ => {}
            }
        }
    }
}

impl Object {
    /// Bambu teptuku nuspalvintas trikampis: medis, kuriame trikampis dalijamas į 2-4 dalis.
    fn paint(&mut self, t: [u32; 3], code: &mut impl Iterator<Item = u32>, depth: u32) {
        let nibble = code.next().unwrap_or(0);
        let sides = nibble & 3;
        if sides == 0 || depth > 32 {
            let mut state = nibble >> 2;
            if state == 3 {
                loop {
                    let n = code.next().unwrap_or(0);
                    state += n;
                    if n != 15 {
                        break;
                    }
                }
            }
            let color = if state == 0 { Color::Inherit } else { Color::Filament(state as usize) };
            self.groups.entry(color).or_default().extend(t);
            return;
        }
        let s = (nibble >> 2) as usize;
        let [a, b, c] = [t[s % 3], t[(s + 1) % 3], t[(s + 2) % 3]];
        let children = match sides {
            1 => {
                let bc = self.middle(b, c);
                vec![[a, b, bc], [bc, c, a]]
            }
            2 => {
                let (ab, ac) = (self.middle(a, b), self.middle(a, c));
                vec![[a, ab, ac], [ab, b, ac], [b, c, ac]]
            }
            _ => {
                let (ab, bc, ca) = (self.middle(a, b), self.middle(b, c), self.middle(c, a));
                vec![[a, ab, ca], [ab, b, bc], [bc, c, ca], [ab, bc, ca]]
            }
        };
        // Dalys faile surašytos atvirkštine tvarka.
        for child in children.into_iter().rev() {
            self.paint(child, code, depth + 1);
        }
    }

    fn middle(&mut self, a: u32, b: u32) -> u32 {
        self.verts.push((self.verts[a as usize] + self.verts[b as usize]) * 0.5);
        self.verts.len() as u32 - 1
    }
}

fn read_text(zip: &mut ZipArchive<impl Read + Seek>, name: &str) -> Option<String> {
    let mut bytes = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn root_path(rels: &str) -> Option<String> {
    let mut xml = Reader::from_str(rels);
    loop {
        match xml.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) if attr(&e, "Type").is_some_and(|t| t.ends_with("/3dmodel")) => {
                return attr(&e, "Target").map(|t| t.trim_start_matches('/').to_string());
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// `"filament_colour": ["#RRGGBB", ...]` iš Bambu projekto nustatymų.
fn filament_colors(json: &str) -> Vec<Rgb> {
    let list = json.split_once("\"filament_colour\"").and_then(|(_, rest)| {
        let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('[')?;
        rest.split_once(']')
    });
    let Some((list, _)) = list else { return Vec::new() };
    list.split(',')
        .enumerate()
        .map(|(i, c)| hex(c.trim().trim_matches('"')).unwrap_or(PALETTE[i % PALETTE.len()]))
        .collect()
}

fn attr(e: &BytesStart, name: &str) -> Option<String> {
    let a = e.attributes().with_checks(false).flatten().find(|a| a.key.local_name().as_ref() == name)?;
    a.normalized_value(XmlVersion::Implicit1_0).ok().map(|v| v.into_owned())
}

fn number(e: &BytesStart, name: &str) -> Option<u32> {
    attr(e, name)?.trim().parse().ok()
}

fn hex(s: &str) -> Option<Rgb> {
    let n = u32::from_str_radix(s.strip_prefix('#')?.get(..6)?, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn matrix(s: &str) -> Res<Mat4> {
    let m = s.split_whitespace().map(str::parse).collect::<Result<Vec<f32>, _>>()?;
    if m.len() != 12 {
        return Err("neteisinga transformacija".into());
    }
    Ok(Mat4::new(
        m[0], m[1], m[2], 0.0, m[3], m[4], m[5], 0.0, m[6], m[7], m[8], 0.0, m[9], m[10], m[11], 1.0,
    ))
}

/// Visų objektų ribos: mažiausias ir didžiausias taškas.
pub fn bounds(scene: &Scene) -> (Vec3, Vec3) {
    let mut min = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
    let mut max = -min;
    for i in &scene.instances {
        for v in &scene.objects[&i.key].verts {
            let p = (i.transform * v.extend(1.0)).truncate();
            if p.magnitude2().is_finite() {
                min = min.zip(p, f32::min);
                max = max.zip(p, f32::max);
            }
        }
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn pack(files: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap()
    }

    fn area(o: &Object, color: Color) -> f32 {
        o.groups.get(&color).map_or(0.0, |g| {
            g.chunks(3)
                .map(|t| {
                    let [a, b, c] = [0, 1, 2].map(|i| o.verts[t[i] as usize]);
                    (b - a).cross(c - a).magnitude() / 2.0
                })
                .sum()
        })
    }

    #[test]
    fn bambu_project() {
        let mesh = |id, paint| {
            format!(
                r#"<object id="{id}"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="8" y="0" z="0"/>
                <vertex x="0" y="8" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2" {paint}/></triangles></mesh></object>"#
            )
        };
        // 3 = dalijimas į 4; vaikai: 2 gija, 3 gija (0C), nedažyta, nedažyta.
        let inner = format!(
            "<model><resources>{}{}{}</resources></model>",
            mesh(1, ""),
            mesh(2, ""),
            mesh(3, r#"paint_color="000C83""#)
        );
        let root = r#"<model xmlns:p="p"><resources><object id="9"><components>
            <component p:path="/3D/Objects/a&amp;b.model" objectid="1" transform="1 0 0 0 1 0 0 0 1 5 0 0"/>
            <component p:path="/3D/Objects/a&amp;b.model" objectid="2"/>
            <component p:path="/3D/Objects/a&amp;b.model" objectid="3"/></components></object></resources>
            <build><item objectid="9" transform="1 0 0 0 1 0 0 0 1 10 0 0"/>
            <item objectid="9" transform="0 1 0 -1 0 0 0 0 1 400 0 0"/></build></model>"#;
        let config = r#"<config><object id="9"><metadata key="extruder" value="1"/>
            <part id="1" subtype="normal_part"><metadata key="extruder" value="2"/></part>
            <part id="2" subtype="modifier_part"/><part id="3" subtype="normal_part"/></object></config>"#;
        let scene = Scene::load(pack(&[
            ("3D/3dmodel.model", root),
            ("3D/Objects/a&b.model", &inner),
            ("Metadata/model_settings.config", config),
            ("Metadata/project_settings.config", r##"{"filament_colour": ["#FF0000", "#00FF00FF"]}"##),
        ]))
        .unwrap();
        assert_eq!(scene.instances.len(), 4); // modifikatorius praleistas
        assert_eq!(scene.instances[0].color, [0, 255, 0]);
        assert_eq!(scene.instances[1].color, [255, 0, 0]);
        let (min, max) = bounds(&scene);
        assert_eq!((min.x, max.x), (10.0, 400.0));
        assert_eq!(max.y, 13.0); // pasukta 90°: x=5+8 tampa y
        let painted = &scene.objects[&("3D/Objects/a&b.model".to_string(), 3)];
        assert_eq!(area(painted, Color::Filament(2)), 8.0);
        assert_eq!(area(painted, Color::Filament(3)), 8.0);
        assert_eq!(area(painted, Color::Inherit), 16.0);
    }

    #[test]
    fn bad_files() {
        assert!(Scene::load(Cursor::new(b"ne zip".to_vec())).is_err());
        assert!(Scene::load(pack(&[("3D/3dmodel.model", "<model/>")])).is_err());
        let cycle = r#"<model><object id="1"><components><component objectid="1"/></components></object>
            <build><item objectid="1"/></build></model>"#;
        assert!(Scene::load(pack(&[("3D/3dmodel.model", cycle)])).is_err());
    }

    /// Tikri failai: SAMPLES=aplankas cargo test -- --nocapture
    #[test]
    fn samples() {
        let Ok(dir) = std::env::var("SAMPLES") else { return };
        for f in std::fs::read_dir(dir).unwrap() {
            let path = f.unwrap().path();
            let s = Scene::load(std::fs::File::open(&path).unwrap()).unwrap();
            let mut colors: Vec<Rgb> = Vec::new();
            let mut triangles = 0;
            for i in &s.instances {
                for (c, g) in &s.objects[&i.key].groups {
                    colors.push(s.rgb(*c, i.color));
                    triangles += g.len() / 3;
                }
            }
            colors.sort();
            colors.dedup();
            println!("{:?}: {} obj, {triangles} tri, {} spalvos, {:?}", path.file_name().unwrap(), s.instances.len(), colors.len(), bounds(&s));
        }
    }
}
