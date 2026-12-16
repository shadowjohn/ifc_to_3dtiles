"""Read-only QA for the CAD tiles exporter. Usage: python tools/verify_cad_tiles.py ROOT [PREVIEW]."""
import collections
import json
import re
import struct
import sys
from pathlib import Path

import numpy as np

# Column vectors, matrices stored column-major in both GLB and tileset.json.
Y_TO_Z = np.array([[1., 0., 0., 0.], [0., 0., -1., 0.], [0., 1., 0., 0.], [0., 0., 0., 1.]])
IDENTITY = np.eye(4)
COUNTS = ("segment_count", "triangle_count", "rendered_count")
MODES = {1: ("segment", 2), 4: ("triangle", 3)}
EPS = float(np.finfo(np.float32).eps)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def integer(data, key):
    v = data[key]
    require(type(v) is int and v >= 0, f"invalid {key}: {v}")
    return v


def numbers(values, size):
    v = np.asarray(values, dtype=np.float64)
    require(v.shape == (size,) and np.isfinite(v).all(), f"expected {size} finite numbers")
    return v


def matrix(data):
    return numbers(data, 16).reshape(4, 4, order="F")


def read_json(path):
    return json.loads(path.read_bytes())


def union(bounds):
    boxes = np.asarray(list(bounds), dtype=np.float64)
    require(len(boxes) > 0, "no rendered bounds")
    return np.array([boxes[:, 0].min(axis=0), boxes[:, 1].max(axis=0)])


def tolerance(extent):
    # One f32 rounding in each GLB, plus subtraction of survey coordinates.
    return 1e-7 + 2 * EPS * float(np.max(np.abs(extent)))


def check_box(tile, bounds, name):
    # Exporter contract is an axis-aligned local box. Padding is reported.
    box = numbers(tile["boundingVolume"]["box"], 12)
    axes = box[3:].reshape(3, 3)
    half = np.diag(axes)
    require((half > 0).all() and np.array_equal(axes, np.diag(half)), f"{name}: expected local XYZ box")
    limits = np.array([box[:3] - half, box[:3] + half])
    padding = np.array([bounds[0] - limits[0], limits[1] - bounds[1]])
    outside = max(0., -float(padding.min()))
    require(outside <= tolerance(bounds), f"{name}: vertices outside local box by {outside:.10g} m")
    return {"outside_m": outside, "max_padding_m": max(0., float(padding.max())),
            "bounds_m": bounds.tolist(), "box_m": limits.tolist()}


def load_glb(path, origin, scale):
    raw = path.read_bytes()
    magic, version, size, length, tag = struct.unpack_from("<4sIII4s", raw)
    require((magic, version, size, tag) == (b"glTF", 2, len(raw), b"JSON"), "invalid GLB header")
    doc = json.loads(raw[20:20 + length])
    length_bin, tag_bin = struct.unpack_from("<I4s", raw, 20 + length)
    binary = memoryview(raw)[28 + length:]
    require(tag_bin == b"BIN\0" and len(binary) == length_bin, "invalid GLB binary chunk")
    [buffer] = doc["buffers"]
    require("uri" not in buffer and 0 <= length_bin - integer(buffer, "byteLength") <= 3, "unexpected GLB buffer")
    [node] = doc["nodes"]
    [mesh] = doc["meshes"]
    require(node["mesh"] == 0 and doc["scenes"][doc["scene"]]["nodes"] == [0], "unexpected scene layout")
    require(not any(k in node for k in ("rotation", "translation", "scale", "children")), "unexpected node transforms")
    require(np.array_equal(Y_TO_Z @ matrix(node["matrix"]), IDENTITY), "GLB Z-to-Y matrix does not cancel tile Y-to-Z")
    extras = node["extras"]
    require(np.array_equal(numbers(extras["origin_wcs"], 3), origin) and
            extras["units_to_meters"] == scale, "GLB extras do not match part report")

    def accessor(index):
        a = doc["accessors"][index]
        view = doc["bufferViews"][integer(a, "bufferView")]
        n = integer(a, "count")
        off = a.get("byteOffset", 0)
        base = view.get("byteOffset", 0)
        stride = view.get("byteStride", 12)
        length = integer(view, "byteLength")
        require(view["buffer"] == 0 and a["type"] == "VEC3" and a["componentType"] == 5126 and
                "sparse" not in a and n > 0 and min(off, base) >= 0 and stride >= 12 and
                off + (n - 1) * stride + 12 <= length and base + length <= buffer["byteLength"],
                f"invalid float32 VEC3 accessor {index}")
        data = np.ndarray((n, 3), dtype="<f4", buffer=binary, offset=base + off, strides=(stride, 4))
        require(np.isfinite(data).all(), f"non-finite values in accessor {index}")
        return data

    streams = {}
    for p in mesh["primitives"]:
        mode = p.get("mode", 4)
        require(mode in MODES and mode not in streams and "indices" not in p, "unexpected GLB primitive layout")
        key, width = MODES[mode]
        attr = p["attributes"]
        position, color = (accessor(integer(attr, name)) for name in ("POSITION", "COLOR_0"))
        require(len(position) == len(color) and len(position) % width == 0, f"invalid {key} vertex count")
        spec = doc["accessors"][attr["POSITION"]]
        require(np.array_equal(position.min(axis=0), numbers(spec["min"], 3).astype("<f4")) and
                np.array_equal(position.max(axis=0), numbers(spec["max"], 3).astype("<f4")),
                f"{key}: POSITION extrema mismatch")
        normals = None
        if mode == 4:
            normals = accessor(integer(attr, "NORMAL"))
            require(len(normals) == len(position) and
                    np.abs(np.einsum("ij,ij->i", normals, normals) - 1).max() < 1e-4, "invalid mesh normals")
        streams[key] = position, color, normals
    return streams


def linear(rgb):
    c = rgb / 255.
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def topology(points, normals):
    # Use exported float32 vertex identities exactly. No tolerance welding.
    # A tile is translated as a whole, so per-handle adjacency is unchanged
    # by the f64 shift. Use f64 differences around a local origin for volume.
    _, vertex_id = np.unique(points, axis=0, return_inverse=True)
    a = vertex_id.reshape(-1, 3).astype(np.int64, copy=False)
    b = a[:, [1, 2, 0]]
    edges = (np.minimum(a, b) * len(points) + np.maximum(a, b)).ravel()
    _, edge_id, count = np.unique(edges, return_inverse=True, return_counts=True)
    signed = np.bincount(edge_id.ravel(), weights=np.sign(b - a).ravel())
    tri = points.reshape(-1, 3, 3).astype(np.float64)
    n = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
    volume = float(np.einsum("ij,ij->", tri[:, 0] - tri[0, 0], n) / 6.)
    dot = np.einsum("ij,ikj->ik", n, normals.reshape(-1, 3, 3))
    return {"open_edges": int(np.count_nonzero(count == 1)),
            "overused_edges": int(np.count_nonzero(count > 2)),
            "same_direction_edges": int(np.count_nonzero((count == 2) & (signed != 0))),
            "degenerate_triangles": int(np.count_nonzero(~np.any(n, axis=1))),
            "opposing_normals": int(np.count_nonzero(np.any(dot < 0, axis=1))),
            "signed_volume_m3": volume}


def issues(record):
    t = record["topology"]
    if not t:
        return {}
    flags = {key: value for key, value in t.items() if key != "signed_volume_m3" and value}
    if t["signed_volume_m3"] <= 0:
        flags["nonpositive_volume"] = 1
    return flags


def summary(records):
    entries = {h: r for h, r in records.items() if r["topology"]}
    problems = [{"handle": h, "kind": r["kind"], "part": r["part"], "partial": r["partial"], **issues(r)}
                for h, r in entries.items() if issues(r)]
    return {"triangle_entities": len(entries),
            "positive_volume_count": sum(r["topology"]["signed_volume_m3"] > 0 for r in entries.values()),
            "signed_volume_m3": sum(r["topology"]["signed_volume_m3"] for r in entries.values()),
            **{key: sum(r["topology"][key] for r in entries.values())
               for key in ("open_edges", "overused_edges", "same_direction_edges", "degenerate_triangles", "opposing_normals")},
            "anomaly_count": len(problems), "anomalies": problems[:50]}


def scan(glb_path, report, base, scale, shift):
    origin = numbers(report["origin_wcs"], 3)
    require(report["units_to_meters"] == scale, "unit scale mismatch")
    expected = (origin - base) * scale
    error = float(np.abs(expected - shift).max())
    require(error < 1e-7 + 1e-12 * float(np.abs(expected).max()), f"incorrect tile translation by {error:.12g} m")
    streams = load_glb(glb_path, origin, scale)
    cursor = {"segment": 0, "triangle": 0}
    records = {}
    max_color_error = 0.
    for e in report["entities"]:
        h = e["handle"]
        rgb = numbers(e["color_rgb"], 3)
        require(np.all((rgb >= 0) & (rgb <= 255) & (rgb == np.floor(rgb))), f"{h}: invalid RGB")
        expected_color = linear(rgb)
        pieces, topo = [], None
        for key, width in MODES.values():
            n = integer(e, key + "_count")
            start = integer(e, key + "_start")
            require(start == cursor[key], f"{h}: noncontiguous {key} range")
            cursor[key] += n
            if not n:
                continue
            pos, colors, normals = streams[key]
            take = slice(start * width, (start + n) * width)
            pts = pos[take]
            require(len(pts) == width * n, f"{h}: out-of-bounds {key} range")
            err = float(np.abs(colors[take] - expected_color).max())
            require(err <= 5e-7, f"{h}: COLOR_0 disagrees with RGB by {err}")
            max_color_error = max(max_color_error, err)
            pieces.append([pts.min(axis=0), pts.max(axis=0)])
            if width == 3:
                topo = topology(pts, normals[take])
        if not pieces:
            continue
        require(h not in records, f"duplicate rendered handle {h}")
        local = union(pieces)
        collapsed = (e.get("details") or {}).get("collapsed_triangles", 0)
        require(type(collapsed) is int and collapsed >= 0, f"{h}: invalid collapsed count")
        records[h] = {"bounds": local + shift, "tolerance": tolerance(local), "rgb": rgb.tolist(),
                      "topology": topo, "kind": e["kind"], "part": glb_path.name,
                      "partial": (e.get("details") or {}).get("partial") is True,
                      "segments": e["segment_count"], "triangles": e["triangle_count"], "collapsed": collapsed}
    for key, width in MODES.values():
        n = len(streams[key][0]) if key in streams else 0
        require(width * cursor[key] == n and cursor[key] == integer(report, key + "_count"),
                f"{key}: report, entity ranges and GLB count disagree")
    require(len(records) == integer(report, "rendered_count") and
            len(report["entities"]) == integer(report, "entity_count"), "entity count mismatch")
    bounds = union(np.array([p.min(axis=0), p.max(axis=0)]) for p, _, _ in streams.values())
    require(np.array_equal(bounds + shift, union(e["bounds"] for e in records.values())), "reassembled extent mismatch")
    return records, bounds, error, max_color_error


def compare(preview, root_report, records, base, scale):
    reports = [p for p in (preview / "dgn_report.json", preview / "dwg_report.json") if p.is_file()]
    require(len(reports) == 1, "expected one preview dgn_report.json or dwg_report.json")
    report = read_json(reports[0])
    if root_report.get("file"):
        require(root_report["file"] == report["file"], "different source files")
    shift = (numbers(report["origin_wcs"], 3) - base) * scale
    reference, _, _, _ = scan(preview / "linework.glb", report, base, scale, shift)
    errors = []
    deltas = []
    changed = []
    max_error = 0.
    worst_handle = None
    for h in sorted(reference.keys() | records.keys()):
        if h not in reference or h not in records:
            errors.append({"handle": h, "missing_in": "tiles" if h not in records else "preview"})
            continue
        ref, tile = reference[h], records[h]
        if issues(ref) != issues(tile):
            changed.append({"handle": h, "preview": issues(ref), "tiles": issues(tile)})
        if ref["rgb"] != tile["rgb"]:
            errors.append({"handle": h, "preview_rgb": ref["rgb"], "tile_rgb": tile["rgb"]})
        if ref["segments"] != tile["segments"]:
            errors.append({"handle": h, "preview_segments": ref["segments"], "tile_segments": tile["segments"]})
        diff = float(np.abs(ref["bounds"] - tile["bounds"]).max())
        bound = ref["tolerance"] + tile["tolerance"]
        if diff > max_error:
            max_error, worst_handle = diff, h
        if diff > bound:
            errors.append({"handle": h, "bounds_error_m": diff, "tolerance_m": bound})
        # Only forgive a count change when the exporter explicitly accounts for
        # it as a pair of vertices collapsing after conversion to local f32.
        if ref["triangles"] != tile["triangles"] or ref["collapsed"] != tile["collapsed"]:
            same_source = ref["triangles"] + ref["collapsed"] == tile["triangles"] + tile["collapsed"]
            row = {"handle": h, "preview_triangles": ref["triangles"], "tile_triangles": tile["triangles"],
                   "preview_collapsed": ref["collapsed"], "tile_collapsed": tile["collapsed"],
                   "explained_by_rounding": same_source}
            deltas.append(row)
            if not same_source:
                errors.append(row)
    return {"file": report.get("file"), "preview_counts": {k: report[k] for k in COUNTS},
            "preview_topology": summary(reference), "topology_changes": changed,
            "matched_handles": len(reference.keys() & records.keys()), "max_bounds_delta_m": max_error,
            "worst_bounds_handle": worst_handle, "triangle_count_changes": deltas,
            "mismatch_count": len(errors), "mismatches": errors[:50]}


def check_zones(root, tileset, report, parts):
    # Zone entry points reuse coordinates AND files from the full tree. They
    # differ only in the relative URIs, selected children and local root box.
    by_uri = {item["uri"]: item for item in parts}
    groups = collections.defaultdict(dict)
    for child in tileset["root"]["children"]:
        uri = child["content"]["uri"]
        folder, name = uri.rsplit("/", 1)
        if folder != "tiles":
            groups[folder][name] = child
    entries = {zone["uri"]: zone for zone in report.get("zones", [])}
    expected = {folder + "/tileset.json" for folder in groups}
    if "zones" in report:
        require(set(entries) == expected and len(entries) == len(report["zones"]), "zone manifest mismatch")
    if groups:
        require("extras" in tileset, "zoned root missing coordinate frame")
    results = []
    for folder, children in sorted(groups.items()):
        uri = folder + "/tileset.json"
        path = root / uri
        require(path.resolve().is_relative_to(root.resolve()), f"nonlocal zone path {uri}")
        doc = read_json(path)
        tree = doc["root"]
        frame = doc["extras"]
        require(doc["asset"]["version"] == "1.1" and "content" not in tree and "contents" not in tree,
                f"{uri}: invalid zone root")
        if "transform" in tree:
            require(np.array_equal(matrix(tree["transform"]), IDENTITY), f"{uri}: misplaced zone root")
        for key in ("origin_wcs", "units_to_meters", "coordinates", "georeferenced"):
            if key in tileset["extras"]:
                require(frame[key] == tileset["extras"][key], f"{uri}: {key} differs from full tileset")
        if "zone" in frame:
            require(integer(frame, "zone") == int(folder.rsplit("_", 1)[1]), f"{uri}: wrong zone number")
        found = set()
        for child in tree["children"]:
            name = child["content"]["uri"]
            require(name in children and name not in found, f"{uri}: unknown or duplicate local GLB {name}")
            found.add(name)
            source = children[name]
            require(not child.get("children") and "contents" not in child and
                    child["transform"] == source["transform"] and
                    child["boundingVolume"] == source["boundingVolume"] and
                    child["geometricError"] == source["geometricError"], f"{uri}: changed placement or box of {name}")
            require(child["extras"]["report"] == Path(name).with_suffix(".json").name,
                    f"{uri}: wrong local report for {name}")
        require(found == children.keys(), f"{uri}: missing zone children")
        subset = [by_uri[child["content"]["uri"]] for child in children.values()]
        bounds = union(np.array(p["bounds_m"]) + p["translation_m"] for p in subset)
        boxes = union(np.array(p["box_m"]) + p["translation_m"] for p in subset)
        volume = check_box(tree, boxes, uri)
        require(np.allclose(volume["box_m"], boxes, rtol=0., atol=2e-6), f"{uri}: could not reconcile zone extents")
        counts = {"tile_count": len(subset), "partial_count": sum(p["partial_count"] for p in subset),
                  "bytes": sum(p["bytes"] for p in subset)}
        if entries:
            require(all(integer(entries[uri], k) == n for k, n in counts.items()), f"{uri}: incorrect zone totals")
        if "partial_count" in frame:
            require(integer(frame, "partial_count") == counts["partial_count"], f"{uri}: incorrect partial count")
        results.append({"uri": uri, **counts, "center_m": tree["boundingVolume"]["box"][:3],
                        **check_box(tree, bounds, uri)})
    return results


def audit(root, preview=None):
    tileset = read_json(root / "tileset.json")
    report = read_json(root / "cad_report.json")
    base = numbers(report["origin_wcs"], 3)
    scale = float(report["units_to_meters"])
    require(np.isfinite(scale) and scale > 0., "invalid CAD units")
    require(tileset["asset"]["version"] == "1.1", "expected 3D Tiles 1.1")
    if "extras" in tileset:
        frame = tileset["extras"]
        require(np.array_equal(numbers(frame["origin_wcs"], 3), base) and frame["units_to_meters"] == scale,
                "root extras disagree with CAD report")
    tree = tileset["root"]
    require("content" not in tree and "contents" not in tree and tree["children"], "expected content only on root children")
    if "transform" in tree:
        require(np.array_equal(matrix(tree["transform"]), IDENTITY), "nonidentity root placement")
    parts, records = [], {}
    totals = collections.Counter()
    uris = set()
    manifest = {part["uri"]: part for part in report.get("tiles", [])}
    if "tiles" in report:
        require(len(manifest) == len(report["tiles"]) == len(tree["children"]), "invalid tile manifest")
    bytes_sum = 0
    for child in tree["children"]:
        uri = child["content"]["uri"]
        require(re.fullmatch(r"tiles/(?:zone_[0-9]{3,}/)?part_[0-9]+\.glb", uri) and uri not in uris,
                f"invalid or duplicate URI: {uri}")
        uris.add(uri)
        glb = root / uri
        sidecar = glb.with_suffix(".json")
        require(all(p.resolve().is_relative_to(root.resolve()) for p in (glb, sidecar)), "nonlocal tile path")
        try:
            require(not child.get("children") and "contents" not in child, "expected a single GLB leaf")
            t = matrix(child["transform"])
            shift = t[:3, 3]
            translated = IDENTITY.copy()
            translated[:3, 3] = shift
            require(np.array_equal(t, translated), "child transform is not a translation")
            sub = read_json(sidecar)
            size = glb.stat().st_size
            if "source_report" in sub.get("metadata", {}):
                expected_link = "../" * (len(Path(uri).parts) - 1) + "cad_report.json"
                require(sub["metadata"]["source_report"] == expected_link, "wrong parent CAD report")
            meta_path = Path(uri).with_suffix(".json").as_posix()
            if "extras" in child:
                require(child["extras"]["report"] == meta_path, "incorrect child report reference")
            if manifest:
                entry = manifest[uri]
                require(entry["report"] == meta_path and entry["bytes"] == size and
                        entry["origin_wcs"] == sub["origin_wcs"] and all(entry[k] == sub[k] for k in COUNTS),
                        "manifest entry disagrees with part")
                bytes_sum += size
            found, bounds, error, color_error = scan(glb, sub, base, scale, shift)
            duplicates = records.keys() & found.keys()
            require(not duplicates, f"handles already rendered elsewhere: {sorted(duplicates)[:10]}")
            records.update(found)
            partial_count = sum(r["partial"] for r in found.values())
            require(partial_count == integer(sub, "partial_count"), "partial count mismatch")
            counts = {k: integer(sub, k) for k in COUNTS}
            totals.update(counts)
            parts.append({"uri": uri, "translation_m": shift.tolist(), "translation_error_m": error,
                          "bytes": size, "partial_count": partial_count,
                          "max_linear_color_error": color_error, **counts, **check_box(child, bounds, uri)})
        except Exception as exc:
            raise ValueError(f"{uri}: {exc}") from exc
    for k in COUNTS:
        require(totals[k] == integer(report, k), f"sum({k})={totals[k]}, root={report[k]}")
    if "tile_count" in report:
        require(integer(report, "tile_count") == len(parts), "tile count mismatch")
    if manifest:
        require(bytes_sum == integer(report, "glb_bytes"), "total GLB bytes mismatch")
    zones = check_zones(root, tileset, report, parts)
    require(sum(p["partial_count"] for p in parts) == integer(report, "partial_count"),
            "root partial count mismatch")
    merged = union(e["bounds"] for e in records.values())
    child_boxes = union(np.array(part["box_m"]) + part["translation_m"] for part in parts)
    check_box(tree, child_boxes, "translated child boxes in root")
    topo = summary(records)
    # CAD linework, sheets and unclosed polyfaces can be intentional. Report
    # their issues too, but only require closure for objects labelled solids.
    solid_errors = sorted(h for h, r in records.items() if r["kind"] == "3DSOLID" and issues(r))
    partial_errors = [h for h in solid_errors if records[h]["partial"]]
    complete_errors = [h for h in solid_errors if not records[h]["partial"]]
    result = {"ok": not solid_errors, "file": report.get("file"), "tile_count": len(parts),
              "zone_count": len(zones), "zones": zones,
              "topology": topo, "invalid_solid_handles": solid_errors,
              "invalid_partial_solid_handles": partial_errors, "invalid_complete_solid_handles": complete_errors,
              "invalid_complete_solid_details": {h: {"part": records[h]["part"], **issues(records[h])}
                                                 for h in complete_errors},
              "invalid_solid_counts": {"partial": len(partial_errors), "declared_complete": len(complete_errors)},
              "origin_wcs": base.tolist(), "units_to_meters": scale, "totals": dict(totals),
              "bounds_wcs": (base + merged / scale).tolist(), "root": check_box(tree, merged, "root"),
              "max_translation_error_m": max(p["translation_error_m"] for p in parts),
              "max_linear_color_error": max(p["max_linear_color_error"] for p in parts),
              "max_tile_box_excess_m": max(p["outside_m"] for p in parts),
              "parts": parts}
    if preview is not None:
        result["comparison"] = compare(preview, report, records, base, scale)
        result["ok"] = result["ok"] and result["comparison"]["mismatch_count"] == 0
    return result


def main():
    try:
        require(len(sys.argv) in (2, 3), "usage: python tools/verify_cad_tiles.py ROOT [PREVIEW]")
        result = audit(*map(Path, sys.argv[1:]))
    except Exception as exc:
        result = {"ok": False, "error": f"{type(exc).__name__}: {exc}"}
    print(json.dumps(result, ensure_ascii=True, allow_nan=False, indent=2))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
