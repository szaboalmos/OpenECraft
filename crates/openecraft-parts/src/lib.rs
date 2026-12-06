//! Shared parts model of OpenECraft, used by the editor and by the parts server.
//!
//! - [`Part`], [`FunctionTemplate`], [`PartsDb`] … – the part data (EPLAN style
//!   product groups, commercial / technical / mounting data, function templates)
//! - part tree filter and grouping ([`PartFilter`])
//! - CSV / JSON import and export ([`to_csv`], [`from_csv`], [`import`]), BMEcat
//!   catalogs with ETIM / eCl@ss features ([`from_bmecat`]), EPLAN parts XML
//!   ([`from_eplan_xml`], [`to_eplan_xml`])
//! - 2D / 3D models of parts with SVG, STL, OBJ and IFC import ([`Model2d`], [`Mesh3d`])
//! - the generic example catalog ([`default_catalog`]) and the manufacturer catalogs
//!   shipped with OpenECraft ([`bundled`])
//! - role based access control of the servers ([`access`])
//! - the HTTP API types of the parts server ([`api`]), its data portal model
//!   (catalogs, lifecycle, attachments, users, faceted search, update check: [`portal`])
//! - accessories that fit other parts ([`accessory`])
//! - meter cabinets, their panels and the roles of devices in them ([`cabinet`])
//! - the EPLAN product groups with their exchange numbers ([`productgroups`])
//! - pin layouts and mating faces of plug connectors ([`connector`])
//! - light distributions of luminaires from LDT and IES files ([`photometry`])
//! - the version history of `CHANGELOG.md` ([`changelog`])

pub mod access;
pub mod accessory;
pub mod api;
pub mod base64;
mod bmecat;
pub mod bundled;
pub mod bvh;
pub mod cabinet;
mod catalog;
pub mod changelog;
mod connection;
pub mod connector;
mod csv;
pub mod dashboard;
mod eplan;
mod filter;
mod graphics;
pub mod mechanics;
pub mod merge;
mod ifc;
pub mod legal;
mod mounting;
mod part;
pub mod photometry;
pub mod portal;
pub mod productgroups;
mod shared;
mod text;
pub mod vec3;
pub mod xml;

pub use accessory::AccessoryMount;
pub use bmecat::{from_bmecat, is_bmecat};
pub use catalog::{add_generated_models, default_catalog, nozzles, shaft, Nozzle, Shaft, GLAND_GAP};
pub use connection::{default_connection_points, points_from_text, points_to_text, upper_side, ConnectionPoint, Exit};
pub use csv::{csv_escape, from_csv, import, parse_csv, to_csv};
pub use eplan::{awg_mm2, from_eplan_documents, from_eplan_xml, is_eplan_xml, language_entries, language_text, to_eplan_xml};
pub use filter::{complete_enclosure, count_value, distinct_counts, distinct_values, enclosure_on_floor, is_enclosure, is_enclosure_body, opening_size, set_mounting_plate, side_openings, size_from_text, EnclosureFilter, EnclosureMounting, EnclosureSort, Grouping, PartFilter, SideOpening, SizeRange};
pub use ifc::parse_ifc;
pub use mounting::{cutout_outline, cutouts_text, parse_cutouts, Cutout, DrillingPattern, MountingData, PlacedCutout, RailMount, RestrictedArea, Restriction, ENCLOSURE_FACES, MOUNTING_KEYS};
pub use graphics::{parse_mesh, parse_obj, parse_stl, parse_svg, parse_svg_with, Mesh3d, MeshBuilder, Model2d, Prim2d, DOOR_PAINT, MAX_TRIANGLES, UNPAINTED};
pub use part::*;
pub use photometry::{parse_photometry, Photometry};
pub use shared::Shared;
pub use text::{date_from_unix, date_time_from_unix, natural_cmp, unix_from_date, wildcard};
