use std::{fmt::Write, sync::Arc};

use egui::Color32;
use kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};
use resvg::{tiny_skia, usvg};

use crate::{ARTBOARD, fonts, geometry, workspace};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Gradient {
    #[default]
    Solid,
    Horizontal,
    Vertical,
    Radial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Paint {
    pub colors: [Option<Color32>; 2],
    pub gradient: Gradient,
}

impl Paint {
    pub fn solid(color: Option<Color32>) -> Self {
        Self {
            colors: [color, None],
            gradient: Gradient::Solid,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Content {
    Element(Element),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Element {
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<Content>,
}

impl Element {
    pub fn new(tag: &str) -> Self {
        Self {
            tag: tag.into(),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    fn parse(node: roxmltree::Node<'_, '_>) -> Option<Self> {
        let tag = node.tag_name();
        if tag
            .namespace()
            .is_some_and(|ns| ns != "http://www.w3.org/2000/svg")
            || matches!(
                tag.name(),
                "script"
                    | "foreignObject"
                    | "animate"
                    | "set"
                    | "animateTransform"
                    | "animateMotion"
            )
        {
            return None;
        }
        let mut element = Self::new(tag.name());
        for attribute in node.attributes() {
            let name = attribute.name();
            let value = attribute.value();
            if name.to_ascii_lowercase().starts_with("on")
                || (name == "href" && !value.starts_with('#') && !value.starts_with("data:image/"))
            {
                continue;
            }
            let name = match attribute.namespace().and_then(|ns| node.lookup_prefix(ns)) {
                Some(prefix) => format!("{prefix}:{name}"),
                None => name.to_owned(),
            };
            element.set(&name, value);
        }
        for child in node.children() {
            if child.is_element() {
                if let Some(child) = Self::parse(child) {
                    element.push(child);
                }
            } else if matches!(
                element.tag.as_str(),
                "text" | "tspan" | "textPath" | "style" | "title" | "desc"
            ) && let Some(text) = child.text()
            {
                element.children.push(Content::Text(text.into()));
            }
        }
        Some(element)
    }

    pub fn path(path: &BezPath) -> Self {
        let mut element = Self::new("path");
        element.set("d", path.to_svg());
        element
    }

    pub fn text(position: Point, text: &str, family: &str) -> Self {
        let mut node = Self::new("text");
        node.set("x", position.x.to_string());
        node.set("y", position.y.to_string());
        node.set("font-size", "40");
        node.set("font-family", family);
        node.set("xml:space", "preserve");
        node.replace_text(text);
        node
    }

    fn replace_text(&mut self, text: &str) {
        let x = self.get("x").unwrap_or("0").to_owned();
        self.children.clear();
        for (index, line) in text.split('\n').enumerate() {
            let mut span = Self::new("tspan");
            span.set("x", &x);
            span.set("dy", if index == 0 { "0" } else { "1.15375em" });
            span.children.push(Content::Text(line.into()));
            self.push(span);
        }
    }

    fn text_content(&self) -> String {
        let mut result = String::new();
        let mut last_y: Option<&str> = self.get("y");
        for child in &self.children {
            match child {
                Content::Text(text) => result.push_str(text),
                Content::Element(span) => {
                    let y = span.get("y");
                    let new_line = span.get("dy").is_some_and(|dy| dy != "0")
                        || (y.is_some() && last_y.is_some() && y != last_y);
                    if new_line && !result.is_empty() {
                        result.push('\n');
                    }
                    if y.is_some() {
                        last_y = y;
                    }
                    result.push_str(&span.text_content());
                }
            }
        }
        result
    }

    pub fn push(&mut self, child: Element) {
        self.children.push(Content::Element(child));
    }

    pub fn set(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some((_, current)) = self.attrs.iter_mut().find(|(key, _)| key == name) {
            *current = value;
        } else {
            self.attrs.push((name.into(), value));
        }
    }

    fn remove(&mut self, name: &str) {
        self.attrs.retain(|(key, _)| key != name);
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn property(&self, name: &str) -> Option<&str> {
        self.get("style")
            .into_iter()
            .flat_map(|style| style.split(';'))
            .filter_map(|declaration| declaration.split_once(':'))
            .filter(|(key, _)| key.trim() == name)
            .map(|(_, value)| value.trim())
            .next_back()
            .or_else(|| self.get(name))
    }

    fn set_property(&mut self, name: &str, value: &str) {
        let mut style = self
            .get("style")
            .unwrap_or_default()
            .split(';')
            .filter(|entry| {
                !entry.is_empty()
                    && !entry
                        .split_once(':')
                        .is_some_and(|(key, _)| key.trim() == name)
            })
            .collect::<Vec<_>>()
            .join(";");
        if !style.is_empty() {
            style.push(';');
        }
        let _ = write!(style, "{name}:{value}");
        self.set("style", style);
    }

    fn set_paint_property(&mut self, name: &str, value: &str) {
        let opacity = if name == "fill" {
            "fill-opacity"
        } else {
            "stroke-opacity"
        };
        self.set_property(opacity, "1");
        self.set_property(name, value);
    }

    fn apply_property(&mut self, name: &str, value: &str) {
        if matches!(self.tag.as_str(), "g" | "a" | "svg" | "switch") {
            for child in &mut self.children {
                if let Content::Element(child) = child {
                    child.apply_property(name, value);
                }
            }
        } else if !resource(&self.tag) && !matches!(self.tag.as_str(), "image") {
            if matches!(name, "fill" | "stroke") {
                self.set_paint_property(name, value);
            } else {
                self.set_property(name, value);
            }
        }
    }

    fn set_outline_width(&mut self, width: f64, transform: Affine) {
        let transform = transform * self.affine();
        if matches!(self.tag.as_str(), "g" | "a" | "svg" | "switch") {
            for child in &mut self.children {
                if let Content::Element(child) = child {
                    child.set_outline_width(width, transform);
                }
            }
        } else if self.tag != "image" && !resource(&self.tag) {
            let scale = transform.determinant().abs().sqrt().max(1e-6);
            self.set_property("stroke-width", &(width / scale).to_string());
        }
    }

    fn affine(&self) -> Affine {
        self.get("transform")
            .and_then(|value| value.parse::<svgtypes::Transform>().ok())
            .map_or(Affine::IDENTITY, |m| {
                Affine::new([m.a, m.b, m.c, m.d, m.e, m.f])
            })
    }

    fn with_transform(mut self, transform: Affine) -> Element {
        if transform != Affine::IDENTITY {
            self.set("transform", matrix(transform * self.affine()));
        }
        self
    }

    fn bezier(&self) -> Option<BezPath> {
        let num = |key: &str| {
            self.get(key)
                .and_then(|value| value.trim_end_matches("px").parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let point = |x, y| Point::new(num(x), num(y));
        Some(match self.tag.as_str() {
            "path" => BezPath::from_svg(self.get("d")?).ok()?,
            "rect" => {
                let corner = point("x", "y");
                let other = corner + Vec2::new(num("width"), num("height"));
                let radius = num("rx").max(num("ry"));
                if radius > 0.0 {
                    Rect::from_points(corner, other)
                        .to_rounded_rect(radius)
                        .to_path(0.1)
                } else {
                    geometry::rectangle(corner, other)
                }
            }
            "circle" => kurbo::Circle::new(point("cx", "cy"), num("r")).to_path(0.1),
            "ellipse" => {
                kurbo::Ellipse::new(point("cx", "cy"), (num("rx"), num("ry")), 0.0).to_path(0.1)
            }
            "line" => geometry::line(point("x1", "y1"), point("x2", "y2")),
            "polygon" | "polyline" => {
                let mut points = svgtypes::PointsParser::from(self.get("points")?);
                let mut path = BezPath::new();
                path.move_to(points.next()?);
                for point in points {
                    path.line_to(point);
                }
                if self.tag == "polygon" {
                    path.close_path();
                }
                path
            }
            _ => return None,
        })
    }

    fn transparent_rect(&self) -> Option<Rect> {
        if self.tag != "rect" {
            return None;
        }
        let transparent = |name| {
            self.property(name)
                .and_then(|value| value.parse::<f64>().ok())
                == Some(0.0)
        };
        if transparent("opacity")
            || transparent("fill-opacity")
            || self.property("fill") == Some("transparent")
        {
            return self.bezier().map(|path| path.bounding_box());
        }
        None
    }

    fn with_path(&self, path: &BezPath) -> Self {
        let mut node = self.clone();
        node.tag = "path".into();
        for attr in [
            "x", "y", "width", "height", "cx", "cy", "rx", "ry", "r", "x1", "y1", "x2", "y2",
            "points",
        ] {
            node.remove(attr);
        }
        node.set("d", path.to_svg());
        node
    }

    fn fill_at(&mut self, point: Point, tolerance: f64, color: &str) -> bool {
        let transform = self.affine();
        if transform.determinant().abs() < 1e-9 {
            return false;
        }
        let point = transform.inverse() * point;
        let tolerance = tolerance / transform.determinant().abs().sqrt();
        if matches!(self.tag.as_str(), "g" | "a" | "svg" | "switch") {
            return self.children.iter_mut().rev().any(|child| match child {
                Content::Element(child) => child.fill_at(point, tolerance, color),
                Content::Text(_) => false,
            });
        }
        let Some(path) = self.bezier() else {
            return false;
        };
        let width = self
            .property("stroke-width")
            .and_then(|value| value.parse().ok())
            .unwrap_or(1.0_f64);
        if !path
            .bounding_box()
            .inflate(width + tolerance, width + tolerance)
            .contains(point)
        {
            return false;
        }
        if self.property("stroke").is_some_and(|value| value != "none")
            && width > 0.0
            && geometry::stroke(&path, width + 2.0 * tolerance).contains(point)
        {
            self.set_paint_property("stroke", color);
            return true;
        }
        let closed = path.elements().contains(&kurbo::PathEl::ClosePath);
        if (closed || self.property("fill") != Some("none")) && path.contains(point) {
            self.set_paint_property("fill", color);
            return true;
        }
        false
    }

    fn erase(&self, eraser: &BezPath, inherited: InheritedStyle<'_>) -> Option<(Vec<Self>, bool)> {
        let transform = self.affine();
        if transform.determinant().abs() < f64::EPSILON {
            return Some((vec![self.clone()], false));
        }
        let style = inherited.resolve(self);
        let eraser = transform.inverse() * eraser;
        if let Some(path) = self.bezier() {
            let has_fill = style.fill != Some("none") && self.tag != "line";
            let has_stroke = style.stroke.is_some_and(|value| value != "none");
            let width = style.stroke_width;
            if (has_fill || has_stroke)
                && path
                    .bounding_box()
                    .inflate(width, width)
                    .intersect(eraser.bounding_box())
                    .area()
                    > 0.0
            {
                if has_fill {
                    let pieces =
                        geometry::difference_contours(&path, &eraser, style.fill_rule == Some("evenodd"));
                    if pieces.len() == 1 && pieces[0] == path {
                        return Some((vec![self.clone()], false));
                    }
                    let elements: Vec<Self> = pieces
                        .into_iter()
                        .enumerate()
                        .map(|(index, piece)| {
                            let mut node = self.with_path(&piece);
                            if index > 0 {
                                node.remove("id");
                            }
                            node
                        })
                        .collect();
                    return (!elements.is_empty()).then_some((elements, true));
                }
                if has_stroke && width > 0.0 {
                    let stroke_outline = geometry::stroke(&path, width);
                    let pieces = geometry::difference_contours(&stroke_outline, &eraser, false);
                    if pieces.len() == 1 && pieces[0] == stroke_outline {
                        return Some((vec![self.clone()], false));
                    }
                    let elements: Vec<Self> = pieces
                        .into_iter()
                        .map(|piece| {
                            let mut node = self.with_path(&piece);
                            node.remove("id");
                            node.set_property("fill", style.stroke.unwrap_or("none"));
                            if let Some(opacity) = style.stroke_opacity {
                                node.set_property("fill-opacity", opacity);
                            }
                            node.set_property("stroke", "none");
                            node
                        })
                        .collect();
                    return (!elements.is_empty()).then_some((elements, true));
                }
            }
        }
        let mut node = self.clone();
        if matches!(node.tag.as_str(), "g" | "a" | "svg" | "switch") {
            let mut changed = false;
            let mut next_children = Vec::with_capacity(self.children.len());
            for child in &self.children {
                match child {
                    Content::Element(child) if !resource(&child.tag) => {
                        if let Some((pieces, child_changed)) = child.erase(&eraser, style) {
                            changed |= child_changed;
                            next_children.extend(pieces.into_iter().map(Content::Element));
                        } else {
                            changed = true;
                        }
                    }
                    _ => next_children.push(child.clone()),
                }
            }
            if next_children.is_empty() {
                return None;
            }
            node.children = next_children;
            return Some((vec![node], changed));
        }
        Some((vec![node], false))
    }

    fn write(&self, output: &mut String) {
        output.push('<');
        output.push_str(&self.tag);
        for (key, value) in &self.attrs {
            let _ = write!(output, " {key}=\"");
            escape(output, value);
            output.push('"');
        }
        if self.children.is_empty() {
            output.push_str("/>");
            return;
        }
        output.push('>');
        for child in &self.children {
            match child {
                Content::Element(child) => child.write(output),
                Content::Text(text) => escape(output, text),
            }
        }
        let _ = write!(output, "</{}>", self.tag);
    }
}

#[derive(Clone, Copy)]
struct InheritedStyle<'a> {
    fill: Option<&'a str>,
    stroke: Option<&'a str>,
    stroke_width: f64,
    stroke_opacity: Option<&'a str>,
    fill_rule: Option<&'a str>,
}

impl<'a> Default for InheritedStyle<'a> {
    fn default() -> Self {
        Self {
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            stroke_opacity: None,
            fill_rule: None,
        }
    }
}

impl<'a> InheritedStyle<'a> {
    fn resolve(self, element: &'a Element) -> Self {
        Self {
            fill: element.property("fill").or(self.fill),
            stroke: element.property("stroke").or(self.stroke),
            stroke_width: element
                .property("stroke-width")
                .and_then(|width| width.parse().ok())
                .unwrap_or(self.stroke_width),
            stroke_opacity: element.property("stroke-opacity").or(self.stroke_opacity),
            fill_rule: element.property("fill-rule").or(self.fill_rule),
        }
    }
}

fn resource(tag: &str) -> bool {
    matches!(
        tag,
        "defs"
            | "style"
            | "title"
            | "desc"
            | "metadata"
            | "linearGradient"
            | "radialGradient"
            | "pattern"
            | "clipPath"
            | "mask"
            | "filter"
            | "marker"
            | "symbol"
    )
}

fn escape(output: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            _ => output.push(ch),
        }
    }
}

pub(crate) fn matrix(transform: Affine) -> String {
    let [a, b, c, d, x, y] = transform.as_coeffs();
    format!("matrix({a} {b} {c} {d} {x} {y})")
}

pub(crate) fn color_hex(color: Color32) -> String {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub(crate) fn color_css(color: Color32) -> String {
    let [r, g, b, alpha] = color.to_srgba_unmultiplied();
    if alpha == 255 {
        color_hex(color)
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{alpha:02x}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    pub node: Element,
    pub transform: Affine,
}

impl Item {
    pub fn new(node: Element) -> Self {
        Self {
            node,
            transform: Affine::IDENTITY,
        }
    }

    pub fn editable_text(&self) -> Option<(Point, String, String, f32)> {
        let (node, transform) = self.single_shape();
        if node.tag != "text" {
            return None;
        }
        let coordinate = |name| {
            node.get(name)
                .and_then(|value| value.parse().ok())
                .unwrap_or(0.0)
        };
        let size: f64 = node
            .property("font-size")
            .and_then(|size| size.trim_end_matches("px").parse().ok())
            .unwrap_or(16.0);
        let scale = (transform * Point::new(0.0, 1.0) - transform * Point::ORIGIN).hypot();
        let family = node.property("font-family").unwrap_or(fonts::FAMILIES[0]);
        Some((
            transform * Point::new(coordinate("x"), coordinate("y")),
            node.text_content(),
            family.to_owned(),
            (size * scale) as f32,
        ))
    }

    pub fn replace_text(&mut self, value: &str, font: Option<&str>) {
        let node = self.node.single_shape_mut();
        if node.text_content() != value {
            node.replace_text(value);
        }
        if let Some(font) = font {
            node.set_property("font-family", font);
        }
    }

    fn element(&self) -> Element {
        self.node.clone().with_transform(self.transform)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Vector {
    pub items: Vec<Item>,
    pub board: Rect,
    resources: Vec<Element>,
    root_attrs: Vec<(String, String)>,
    next_gradient: u64,
}

impl Default for Vector {
    fn default() -> Self {
        Self::new(ARTBOARD)
    }
}

impl Vector {
    pub fn new(board: Rect) -> Self {
        Self {
            board,
            items: Vec::new(),
            resources: Vec::new(),
            root_attrs: Vec::new(),
            next_gradient: 0,
        }
    }

    pub fn import(svg: &str, center: Point, board: Rect) -> Result<Self, String> {
        let xml = roxmltree::Document::parse_with_options(
            svg.trim_start_matches('\u{feff}'),
            roxmltree::ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        )
        .map_err(|error| error.to_string())?;
        let root = xml.root_element();
        if root.tag_name().name() != "svg" {
            return Err("Costume data has no SVG root".into());
        }
        let root_element = Element::parse(root).ok_or("Invalid SVG namespace")?;
        let mut vector = Self::new(board);
        vector.root_attrs.extend(root.namespaces().filter_map(|ns| {
            ns.name()
                .filter(|prefix| !matches!(*prefix, "xml" | "xlink"))
                .map(|prefix| (format!("xmlns:{prefix}"), ns.uri().into()))
        }));
        let transform = Affine::translate(board.center().to_vec2() - center.to_vec2() * 2.0)
            * Affine::scale(2.0)
            * root_element.affine();
        vector
            .root_attrs
            .extend(root_element.attrs.into_iter().filter(|(key, _)| {
                !matches!(
                    key.as_str(),
                    "x" | "y"
                        | "width"
                        | "height"
                        | "viewBox"
                        | "version"
                        | "transform"
                        | "preserveAspectRatio"
                        | "overflow"
                )
            }));
        for child in root_element.children {
            if let Content::Element(node) = child {
                if resource(&node.tag) {
                    vector.resources.push(node);
                } else {
                    vector.items.push(Item { node, transform });
                }
            }
        }
        let _ = vector.tree()?;
        Ok(vector)
    }

    fn svg(&self, size: [f64; 2], transform: Affine, annotate: bool) -> String {
        let [width, height] = size;
        let mut output = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{width}\" height=\"{height}\""
        );
        for (name, value) in &self.root_attrs {
            let _ = write!(output, " {name}=\"");
            escape(&mut output, value);
            output.push('"');
        }
        output.push('>');
        for resource in &self.resources {
            resource.write(&mut output);
        }
        for (index, item) in self.items.iter().enumerate() {
            if annotate {
                let _ = write!(
                    output,
                    "<g id=\"rw_Paint_Item_{index}\" transform=\"{}\">",
                    matrix(item.transform)
                );
                item.node.write(&mut output);
                output.push_str("</g>");
            } else {
                item.node
                    .clone()
                    .with_transform(transform * item.transform)
                    .write(&mut output);
            }
        }
        output.push_str("</svg>");
        output
    }

    pub fn tree(&self) -> Result<usvg::Tree, String> {
        self.tree_with_fonts(&fonts::ProjectFonts::default())
    }

    pub fn tree_with_fonts(&self, project: &fonts::ProjectFonts) -> Result<usvg::Tree, String> {
        let svg = self.svg(
            [self.board.width(), self.board.height()],
            Affine::IDENTITY,
            true,
        );
        usvg::Tree::from_str(&svg, &fonts::svg_options(project)).map_err(|error| error.to_string())
    }

    pub fn export(&self, tree: Option<&usvg::Tree>) -> (String, Point) {
        let bounds = union_bounds(self.items.iter().enumerate().filter_map(|(index, item)| {
            let drawn = tree.and_then(|tree| bounds(tree, index));
            let transparent = item
                .node
                .transparent_rect()
                .map(|rect| (item.transform * item.node.affine()).transform_rect_bbox(rect));
            match (drawn, transparent) {
                (Some(art), Some(padding)) => Some(art.union(padding)),
                (art, padding) => art.or(padding),
            }
        }))
        .map(|bounds| bounds.intersect(workspace(self.board)))
        .filter(|rect| rect.width() > 0.0 && rect.height() > 0.0);
        let Some(bounds) = bounds else {
            return (
                Self::default().svg([1.0, 1.0], Affine::IDENTITY, false),
                Point::ORIGIN,
            );
        };
        let origin = bounds.origin();
        let transform = Affine::scale(0.5) * Affine::translate(-origin.to_vec2());
        let center = (self.board.center() - origin) * 0.5;
        (
            self.svg(
                [bounds.width() / 2.0, bounds.height() / 2.0],
                transform,
                false,
            ),
            center.to_point(),
        )
    }

    pub fn raster_item(data_url: &str, rect: Rect) -> Item {
        let mut node = Element::new("image");
        node.set("x", rect.x0.to_string());
        node.set("y", rect.y0.to_string());
        node.set("width", rect.width().to_string());
        node.set("height", rect.height().to_string());
        node.set("xlink:href", data_url);
        Item::new(node)
    }

    pub fn paint(&mut self, paint: Paint) -> String {
        if paint.gradient == Gradient::Solid {
            return paint.colors[0].map_or_else(|| "none".into(), color_css);
        }
        let id = loop {
            let id = format!("rw_Paint_Gradient_{}", self.next_gradient);
            self.next_gradient += 1;
            if !self.resources.iter().any(|resource| resource.has_id(&id)) {
                break id;
            }
        };
        let mut node = Element::new(if paint.gradient == Gradient::Radial {
            "radialGradient"
        } else {
            "linearGradient"
        });
        node.set("id", &id);
        if paint.gradient == Gradient::Vertical {
            node.set("x2", "0%");
            node.set("y2", "100%");
        }
        for (index, color) in paint.colors.into_iter().enumerate() {
            let mut stop = Element::new("stop");
            stop.set("offset", index.to_string());
            if let Some(color) = color {
                stop.set("stop-color", color_hex(color));
                if color.a() < 255 {
                    stop.set("stop-opacity", (f64::from(color.a()) / 255.0).to_string());
                }
            } else {
                stop.set(
                    "stop-color",
                    paint.colors[1 - index].map_or_else(|| "#000000".into(), color_hex),
                );
                stop.set("stop-opacity", "0");
            }
            node.push(stop);
        }
        self.resources.push(node);
        format!("url(#{id})")
    }

    pub fn fill_at(&mut self, point: Point, paint: Paint, tolerance: f64, target: Option<usize>) {
        let original_resource_count = self.resources.len();
        let original_gradient = self.next_gradient;
        let color = self.paint(paint);
        for (index, item) in self.items.iter_mut().enumerate().rev() {
            if target.is_some_and(|hit| index < hit) {
                break;
            }
            let transform = item.transform;
            if transform.determinant().abs() > 1e-9
                && item.node.fill_at(
                    transform.inverse() * point,
                    tolerance / transform.determinant().abs().sqrt(),
                    &color,
                )
            {
                return;
            }
            if target == Some(index) && item.node.tag == "text" {
                item.node.set_paint_property("fill", &color);
                return;
            }
        }
        self.resources.truncate(original_resource_count);
        self.next_gradient = original_gradient;
    }

    pub fn apply_paint(&mut self, selection: &[usize], property: &str, paint: Paint) {
        let value = self.paint(paint);
        for &index in selection {
            if let Some(item) = self.items.get_mut(index) {
                item.node.apply_property(property, &value);
            }
        }
    }

    pub fn apply_property(&mut self, selection: &[usize], property: &str, value: &str) {
        for &index in selection {
            if let Some(item) = self.items.get_mut(index) {
                item.node.apply_property(property, value);
            }
        }
    }

    pub fn set_outline_width(&mut self, indexes: &[usize], width: f64) {
        for &index in indexes {
            let item = &mut self.items[index];
            item.node.set_outline_width(width, item.transform);
        }
    }

    pub fn group(&mut self, selection: &[usize]) -> Vec<usize> {
        let mut node = Element::new("g");
        for &index in selection {
            node.push(self.items[index].element());
        }
        let at = selection[selection.len() - 1] + 1 - selection.len();
        self.delete(selection);
        self.items.insert(at, Item::new(node));
        vec![at]
    }

    pub fn is_group(&self, index: usize) -> bool {
        self.items[index].node.tag == "g"
    }

    pub fn ungroup(&mut self, selection: &[usize]) -> Vec<usize> {
        let mut selected = vec![];
        let previous = std::mem::take(&mut self.items);
        for (index, item) in previous.into_iter().enumerate() {
            let is_selected = selection.contains(&index);
            if is_selected && item.node.tag == "g" {
                let mut wrapper = item.node;
                let children = std::mem::take(&mut wrapper.children);
                for child in children {
                    if let Content::Element(child) = child {
                        let mut node = child.with_transform(wrapper.affine());
                        for (key, value) in &wrapper.attrs {
                            if !matches!(key.as_str(), "id" | "transform")
                                && node.get(key).is_none()
                            {
                                node.set(key, value);
                            }
                        }
                        selected.push(self.items.len());
                        self.items.push(Item {
                            node,
                            transform: item.transform,
                        });
                    }
                }
            } else {
                if is_selected {
                    selected.push(self.items.len());
                }
                self.items.push(item);
            }
        }
        selected
    }

    pub fn order(&mut self, selection: &[usize], forward: bool, end: bool) -> Vec<usize> {
        let len = self.items.len();
        let mut order: Vec<_> = (0..len).collect();
        if end {
            order.sort_by_key(|index| selection.contains(index) == forward);
        } else if forward {
            for i in (1..len).rev() {
                if selection.contains(&order[i - 1]) && !selection.contains(&order[i]) {
                    order.swap(i - 1, i);
                }
            }
        } else {
            for i in 1..len {
                if selection.contains(&order[i]) && !selection.contains(&order[i - 1]) {
                    order.swap(i - 1, i);
                }
            }
        }
        let old = std::mem::take(&mut self.items);
        let mut old = old.into_iter().map(Some).collect::<Vec<_>>();
        let selected = order
            .iter()
            .enumerate()
            .filter_map(|(i, index)| selection.contains(index).then_some(i))
            .collect();
        self.items = order
            .into_iter()
            .filter_map(|index| old[index].take())
            .collect();
        selected
    }

    pub fn delete(&mut self, selection: &[usize]) {
        for &index in selection.iter().rev() {
            self.items.remove(index);
        }
    }

    pub fn erase(&mut self, eraser: &BezPath, selection: &[usize]) -> Option<Vec<usize>> {
        let run = |items: &[Item], only: Option<&[usize]>| -> (Vec<Item>, Vec<usize>, bool) {
            let mut next = Vec::with_capacity(items.len());
            let mut next_selection = Vec::new();
            let mut changed = false;
            for (index, item) in items.iter().enumerate() {
                let targeted = only.is_none_or(|indices| indices.contains(&index));
                let transform = item.transform;
                if !targeted || transform.determinant().abs() < f64::EPSILON {
                    if only.is_some_and(|indices| indices.contains(&index)) {
                        next_selection.push(next.len());
                    }
                    next.push(item.clone());
                    continue;
                }
                if let Some((pieces, item_changed)) =
                    item.node
                        .erase(&(transform.inverse() * eraser), InheritedStyle::default())
                {
                    changed |= item_changed;
                    for node in pieces {
                        if only.is_some() {
                            next_selection.push(next.len());
                        }
                        next.push(Item { node, transform });
                    }
                } else {
                    changed = true;
                }
            }
            (next, next_selection, changed)
        };
        if !selection.is_empty() {
            let (next, next_selection, changed) = run(&self.items, Some(selection));
            if changed {
                self.items = next;
                return Some(next_selection);
            }
        }
        let (next, _, changed) = run(&self.items, None);
        if changed {
            self.items = next;
            return Some(Vec::new());
        }
        None
    }

    pub fn anchors(&self, index: usize) -> Option<(BezPath, Affine)> {
        let item = self.items.get(index)?;
        let (node, transform) = item.single_shape();
        Some((node.bezier()?, transform))
    }

    pub fn snap_endpoint(&self, point: Point, tolerance: f64) -> Option<Point> {
        self.items.iter().rev().find_map(|item| {
            let path = item.node.bezier()?;
            let segments = path.elements();
            if segments.len() < 2
                || segments[1..]
                    .iter()
                    .any(|el| matches!(el, kurbo::PathEl::ClosePath | kurbo::PathEl::MoveTo(_)))
            {
                return None;
            }
            let transform = item.transform * item.node.affine();
            [segments[0], segments[segments.len() - 1]]
                .into_iter()
                .filter_map(geometry::endpoint)
                .map(|endpoint| transform * endpoint)
                .find(|endpoint| endpoint.distance(point) < tolerance)
        })
    }

    pub fn replace_path(&mut self, index: usize, path: &BezPath) {
        if let Some(item) = self.items.get_mut(index) {
            let node = item.node.single_shape_mut();
            *node = node.with_path(path);
        }
    }

    pub fn copy(&self, selection: &[usize]) -> Self {
        let mut copy = self.clone();
        copy.items = selection
            .iter()
            .map(|&index| self.items[index].clone())
            .collect();
        copy
    }

    pub fn paste(&mut self, clipboard: &Self, offset: Vec2) -> Vec<usize> {
        let range = self.items.len()..self.items.len() + clipboard.items.len();
        if self.resources != clipboard.resources
            || self.root_attrs != clipboard.root_attrs
            || clipboard.items.iter().any(|item| item.node.contains_ids())
        {
            // Scope copied IDs so their references resolve independently of the originals.
            let mut clipboard = clipboard.clone();
            let prefix = format!("rw_Paste_{}_", self.next_gradient);
            self.next_gradient += 1;
            let mut ids = Vec::new();
            for element in clipboard
                .resources
                .iter()
                .chain(clipboard.items.iter().map(|item| &item.node))
            {
                element.collect_ids(&mut ids);
            }
            for element in clipboard
                .resources
                .iter_mut()
                .chain(clipboard.items.iter_mut().map(|item| &mut item.node))
            {
                element.rewrite_ids(&ids, &prefix);
            }
            self.resources.extend(clipboard.resources);
            self.items
                .extend(clipboard.items.into_iter().map(|mut item| {
                    for (name, value) in &clipboard.root_attrs {
                        if matches!(
                            name.as_str(),
                            "style" | "fill" | "stroke" | "stroke-width" | "fill-rule"
                        ) && item.node.get(name).is_none()
                        {
                            item.node.set(name, value);
                        }
                    }
                    item.transform = Affine::translate(offset) * item.transform;
                    item
                }));
        } else {
            self.items
                .extend(clipboard.items.iter().cloned().map(|mut item| {
                    item.transform = Affine::translate(offset) * item.transform;
                    item
                }));
        }
        range.collect()
    }
}

impl Item {
    fn single_shape(&self) -> (&Element, Affine) {
        let mut node = &self.node;
        let mut transform = self.transform;
        loop {
            transform *= node.affine();
            match node.children.as_slice() {
                [Content::Element(child)] if node.tag == "g" => node = child,
                _ => return (node, transform),
            }
        }
    }
}

impl Element {
    fn single_shape_mut(&mut self) -> &mut Self {
        if self.tag != "g"
            || self.children.len() != 1
            || !matches!(self.children[0], Content::Element(_))
        {
            return self;
        }
        match &mut self.children[0] {
            Content::Element(child) => child.single_shape_mut(),
            _ => unreachable!(),
        }
    }

    fn has_id(&self, id: &str) -> bool {
        self.get("id") == Some(id)
            || self
                .children
                .iter()
                .any(|child| matches!(child, Content::Element(child) if child.has_id(id)))
    }

    fn contains_ids(&self) -> bool {
        self.get("id").is_some()
            || self
                .children
                .iter()
                .any(|child| matches!(child, Content::Element(child) if child.contains_ids()))
    }

    fn collect_ids(&self, ids: &mut Vec<String>) {
        if let Some(id) = self.get("id") {
            ids.push(id.into());
        }
        for child in &self.children {
            if let Content::Element(child) = child {
                child.collect_ids(ids);
            }
        }
    }

    fn rewrite_ids(&mut self, ids: &[String], prefix: &str) {
        for (name, value) in &mut self.attrs {
            if name == "id" {
                value.insert_str(0, prefix);
            } else {
                *value = prefixed_references(value, ids, prefix);
            }
        }
        for child in &mut self.children {
            match child {
                Content::Element(child) => child.rewrite_ids(ids, prefix),
                Content::Text(text) if self.tag == "style" => {
                    *text = prefixed_references(text, ids, prefix)
                }
                _ => {}
            }
        }
    }
}

fn prefixed_references(value: &str, ids: &[String], prefix: &str) -> String {
    let mut value = value.to_owned();
    for id in ids {
        let pattern = format!("#{id}");
        for (index, _) in value.clone().rmatch_indices(&pattern) {
            if value[index + pattern.len()..]
                .starts_with(|ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
            {
                continue;
            }
            value.insert_str(index + 1, prefix);
        }
    }
    value
}

fn svg_node(tree: &usvg::Tree, index: usize) -> Option<&usvg::Node> {
    tree.node_by_id(&format!("rw_Paint_Item_{index}"))
}

pub(crate) fn bounds(tree: &usvg::Tree, index: usize) -> Option<Rect> {
    let bounds = svg_node(tree, index)?.abs_layer_bounding_box()?;
    Some(Rect::new(
        bounds.left().into(),
        bounds.top().into(),
        bounds.right().into(),
        bounds.bottom().into(),
    ))
}

pub(crate) fn union_bounds(mut it: impl Iterator<Item = Rect>) -> Option<Rect> {
    let first = it.next()?;
    Some(it.fold(first, |bounds, next| bounds.union(next)))
}

pub(crate) fn hit(tree: &usvg::Tree, count: usize, point: Point, tolerance: f64) -> Option<usize> {
    let mut pixmap = tiny_skia::Pixmap::new(9, 9)?;
    let scale = (4.0 / tolerance.max(0.1)) as f32;
    (0..count).rev().find(|&index| {
        let Some(node) = svg_node(tree, index) else {
            return false;
        };
        let Some(bbox) = node.abs_layer_bounding_box() else {
            return false;
        };
        if !bounds(tree, index)
            .is_some_and(|rect| rect.inflate(tolerance, tolerance).contains(point))
        {
            return false;
        }
        pixmap.data_mut().fill(0);
        let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(
            4.5 + (bbox.x() - point.x as f32) * scale,
            4.5 + (bbox.y() - point.y as f32) * scale,
        );
        resvg::render_node(node, transform, &mut pixmap.as_mut());
        pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0)
    })
}

#[derive(Clone, Copy)]
pub(crate) struct SelectionStyle {
    pub fill: Option<Paint>,
    pub stroke: Option<Paint>,
    pub width: Option<f64>,
}

impl SelectionStyle {
    fn from_path(path: &usvg::Path) -> Self {
        let fill = path.fill().map_or(Paint::solid(None), |fill| {
            from_svg_paint(fill.paint(), fill.opacity().get())
        });
        let stroke = path.stroke().map_or(Paint::solid(None), |stroke| {
            from_svg_paint(stroke.paint(), stroke.opacity().get())
        });
        let transform = path.abs_transform();
        let scale = (transform.sx * transform.sy - transform.kx * transform.ky)
            .abs()
            .sqrt();
        let width = path
            .stroke()
            .map_or(0.0, |stroke| f64::from(stroke.width().get() * scale));
        Self {
            fill: Some(fill),
            stroke: Some(stroke),
            width: Some(width),
        }
    }

    fn merge(&mut self, next: Self) {
        if self.fill != next.fill {
            self.fill = None;
        }
        if self.stroke != next.stroke {
            self.stroke = None;
        }
        if self
            .width
            .zip(next.width)
            .is_none_or(|(a, b)| (a - b).abs() > 0.001)
        {
            self.width = None;
        }
    }
}

pub(crate) fn selection_style(tree: &usvg::Tree, indices: &[usize]) -> Option<SelectionStyle> {
    fn collect(node: &usvg::Node, update: &mut impl FnMut(SelectionStyle)) {
        match node {
            usvg::Node::Path(path) => update(SelectionStyle::from_path(path)),
            usvg::Node::Group(group) => {
                for child in group.children() {
                    collect(child, update);
                }
            }
            usvg::Node::Text(text) => {
                for child in text.flattened().children() {
                    collect(child, update);
                }
            }
            usvg::Node::Image(_) => {}
        }
    }
    let mut style: Option<SelectionStyle> = None;
    for node in indices.iter().filter_map(|&index| svg_node(tree, index)) {
        collect(node, &mut |next| {
            if let Some(style) = &mut style {
                style.merge(next);
            } else {
                style = Some(next);
            }
        });
    }
    style
}

fn from_svg_paint(paint: &usvg::Paint, opacity: f32) -> Paint {
    let color = |color: usvg::Color, alpha: f32| {
        let alpha = (alpha * opacity * 255.0).round() as u8;
        (alpha > 0)
            .then(|| Color32::from_rgba_unmultiplied(color.red, color.green, color.blue, alpha))
    };
    let stops = |stops: &[usvg::Stop]| {
        [stops.first(), stops.last()]
            .map(|stop| stop.and_then(|stop| color(stop.color(), stop.opacity().get())))
    };
    match paint {
        usvg::Paint::Color(rgb) => Paint::solid(color(*rgb, 1.0)),
        usvg::Paint::LinearGradient(gradient) => {
            let horizontal =
                (gradient.x2() - gradient.x1()).abs() >= (gradient.y2() - gradient.y1()).abs();
            Paint {
                colors: stops(gradient.stops()),
                gradient: if horizontal {
                    Gradient::Horizontal
                } else {
                    Gradient::Vertical
                },
            }
        }
        usvg::Paint::RadialGradient(gradient) => Paint {
            colors: stops(gradient.stops()),
            gradient: Gradient::Radial,
        },
        usvg::Paint::Pattern(_) => Paint::solid(None),
    }
}

pub(crate) fn render(
    tree: &usvg::Tree,
    width: u32,
    height: u32,
    scale: f32,
    x: f32,
    y: f32,
) -> Option<tiny_skia::Pixmap> {
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(x, y);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    Some(pixmap)
}

pub(crate) type Scene = Arc<usvg::Tree>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_round_trip_preserves_pixels_and_separate_items() {
        let source = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-10 0 80 60">
          <defs><linearGradient id="stripe"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs>
          <path d="M0 0 C20 0 30 15 30 30 L0 30 Z" fill="url(#stripe)"/>
          <g transform="translate(20,10)"><circle cx="24" cy="24" r="10" fill="#12ab34"/></g>
        </svg>"##;
        let mut original = Vector::import(source, (12.0, 16.0).into(), ARTBOARD).unwrap();
        original.items[1].transform =
            Affine::translate(Vec2::new(7.0, -6.0)) * original.items[1].transform;
        let tree = original.tree().unwrap();
        let (svg, center) = original.export(Some(&tree));
        let round_trip = Vector::import(&svg, center, ARTBOARD).unwrap();
        assert_eq!(round_trip.items.len(), 2);
        assert!(round_trip.is_group(1));
        assert!(svg.contains("linearGradient"));
        assert!(svg.contains("C20 0 30 15"));
        let rerender = round_trip.tree().unwrap();
        let original = render(&tree, 300, 300, 1.0, -350.0, -220.0).unwrap();
        let round_trip = render(&rerender, 300, 300, 1.0, -350.0, -220.0).unwrap();
        assert!(
            round_trip.data() == original.data(),
            "reopened SVG changed the rendered pixels"
        );
    }

    #[test]
    fn transparent_bounds_preserve_padding_and_rotation_metadata() {
        let svg = "<svg width='60' height='50'><rect width='60' height='50' opacity='0'/><rect x='10' y='15' width='20' height='20'/></svg>";
        let vector = Vector::import(svg, (23.0, 17.0).into(), ARTBOARD).unwrap();
        let (svg, center) = vector.export(vector.tree().as_ref().ok());
        assert!(svg.contains(r#"width="60" height="50""#));
        assert!(svg.contains(r#"opacity="0""#));
        assert_eq!(center, Point::new(23.0, 17.0));
    }

    #[test]
    fn fill_edits_replace_svg_paint_and_opacity() {
        let source = "<svg><rect width='20' height='20' fill='blue' fill-opacity='0.25'/></svg>";
        let mut vector = Vector::import(source, Point::ORIGIN, ARTBOARD).unwrap();
        vector.apply_paint(
            &[0],
            "fill",
            Paint::solid(Some(Color32::from_rgba_unmultiplied(255, 0, 0, 128))),
        );
        let tree = vector.tree().unwrap();
        let pixmap = render(&tree, 41, 41, 1.0, -480.0, -360.0).unwrap();
        let color = pixmap.pixel(10, 10).unwrap().demultiply();
        assert_eq!(
            [color.red(), color.green(), color.blue(), color.alpha()],
            [255, 0, 0, 128]
        );
    }

    #[test]
    fn selection_reports_individual_and_mixed_svg_paints() {
        let svg = "<svg><rect width='10' height='10' fill='red' stroke='blue' stroke-width='3'/><rect x='10' width='10' height='10' fill='blue'/></svg>";
        let mut vector = Vector::import(svg, Point::ORIGIN, ARTBOARD).unwrap();
        let tree = vector.tree().unwrap();
        let first = selection_style(&tree, &[0]).unwrap();
        assert_eq!(first.fill, Some(Paint::solid(Some(Color32::RED))));
        assert_eq!(first.width, Some(6.0));
        let both = selection_style(&tree, &[0, 1]).unwrap();
        assert_eq!(both.fill, None);
        assert_eq!(both.width, None);

        vector.set_outline_width(&[0], 4.0);
        let tree = vector.tree().unwrap();
        assert_eq!(selection_style(&tree, &[0]).unwrap().width, Some(4.0));
    }

    #[test]
    fn hit_test_follows_item_transform_and_layer_order() {
        let mut vector = Vector::default();
        for x in [0.0, 10.0] {
            let mut node =
                Element::path(&geometry::rectangle((0.0, 0.0).into(), (40.0, 50.0).into()));
            node.set("fill", "#0055ff");
            vector.items.push(Item {
                node,
                transform: Affine::translate(Vec2::new(x + 300.0, 150.0)),
            });
        }
        let tree = vector.tree().unwrap();
        assert_eq!(hit(&tree, 2, (305.0, 170.0).into(), 1.0), Some(0));
        assert_eq!(hit(&tree, 2, (325.0, 170.0).into(), 1.0), Some(1));
        assert_eq!(hit(&tree, 2, (400.0, 170.0).into(), 1.0), None);
        assert_eq!(vector.order(&[0], true, false), vec![1]);
        let tree = vector.tree().unwrap();
        assert_eq!(hit(&tree, 2, (305.0, 170.0).into(), 1.0), Some(1));
    }

    #[test]
    fn bitmap_conversion_embeds_a_raster_and_round_trips() {
        use crate::bitmap::Bitmap;
        let mut bitmap = Bitmap::default();
        bitmap.brush(&[ARTBOARD.center()], 10.0, Some(Color32::RED), false);
        let (url, _, rect) = bitmap.export().unwrap();
        let mut vector = Vector::default();
        vector.items.push(Vector::raster_item(&url, rect));
        let tree = vector.tree().unwrap();
        let (svg, pivot) = vector.export(Some(&tree));
        let loaded = Vector::import(&svg, pivot, ARTBOARD)
            .unwrap()
            .tree()
            .unwrap();
        let pixmap = render(&loaded, 960, 720, 1.0, 0.0, 0.0).unwrap();
        assert!(
            Bitmap::from_pixmap(pixmap).pixels() == bitmap.pixels(),
            "embedded PNG changed the rendered pixels"
        );
    }

    #[test]
    fn erasing_inherited_stroked_group_and_splitting_shapes_works() {
        let svg = r#"<svg width="100" height="100">
            <g fill="none" stroke="black" stroke-width="6">
                <line x1="10" y1="50" x2="90" y2="50"/>
            </g>
            <rect x="10" y="10" width="80" height="20" fill="red"/>
        </svg>"#;
        let mut vector = Vector::import(svg, (50.0, 50.0).into(), ARTBOARD).unwrap();
        // Cut vertically down the middle of the artboard.
        let eraser = geometry::rectangle(
            (ARTBOARD.center().x - 10.0, 0.0).into(),
            (ARTBOARD.center().x + 10.0, 720.0).into(),
        );
        let erased = vector.erase(&eraser, &[]);
        assert!(erased.is_some());
        // The rectangle splits into 2 top-level items plus the group with 2 split stroke halves.
        assert_eq!(vector.items.len(), 3);
    }

    #[test]
    fn scratch_font_names_resolve_and_render_text() {
        for family in fonts::FAMILIES {
            let mut vector = Vector::default();
            vector.items.push(Item::new(Element::text(
                ARTBOARD.center(),
                "Scratch & Rust",
                family,
            )));
            let tree = vector.tree().unwrap();
            assert!(tree.has_text_nodes(), "{family}");
            assert!(bounds(&tree, 0).is_some(), "{family}");
        }
    }
}
