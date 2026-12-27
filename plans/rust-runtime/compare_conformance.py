#!/usr/bin/env python3
"""Compare recorded JSON values with narrowly allow-listed normalization."""
from __future__ import annotations
import argparse
import json
import sys
from pathlib import Path
from typing import Any

class Difference(AssertionError):
    pass

def _ptr(path: tuple[str, ...]) -> str:
    if not path: return ""
    return "/" + "/".join(p.replace("~", "~0").replace("/", "~1") for p in path)

def _matches(pattern: str, path: tuple[str, ...]) -> bool:
    parts = tuple(x.replace("~1", "/").replace("~0", "~") for x in pattern.split("/")[1:]) if pattern else ()
    return len(parts) == len(path) and all(a == "*" or a == b for a, b in zip(parts, path))

def compare(expected: Any, actual: Any, *, id_paths: list[str] = [], volatile_paths: list[str] = []) -> None:
    left_to_right: dict[tuple[type, Any], tuple[type, Any]] = {}
    right_to_left: dict[tuple[type, Any], tuple[type, Any]] = {}
    def walk(left: Any, right: Any, path: tuple[str, ...]) -> None:
        pointer = _ptr(path)
        if any(_matches(p, path) for p in volatile_paths):
            if type(left) is not type(right) and not (isinstance(left, (int,float)) and isinstance(right,(int,float))):
                raise Difference(f"{pointer or '/'}: volatile values changed JSON type")
            return
        if any(_matches(p, path) for p in id_paths):
            lk=(type(left),left); rk=(type(right),right)
            try:
                old_r=left_to_right.get(lk); old_l=right_to_left.get(rk)
            except TypeError as exc:
                raise Difference(f"{pointer or '/'}: ID value is not scalar/hashable") from exc
            if old_r is not None and old_r != rk:
                raise Difference(f"{pointer or '/'}: one expected ID maps to multiple actual IDs")
            if old_l is not None and old_l != lk:
                raise Difference(f"{pointer or '/'}: multiple expected IDs map to one actual ID")
            left_to_right[lk]=rk; right_to_left[rk]=lk
            return
        if type(left) is not type(right):
            if isinstance(left,(int,float)) and not isinstance(left,bool) and isinstance(right,(int,float)) and not isinstance(right,bool):
                if left == right: return
            raise Difference(f"{pointer or '/'}: type differs ({type(left).__name__} vs {type(right).__name__})")
        if isinstance(left, dict):
            lk=set(left); rk=set(right)
            if lk != rk:
                missing=sorted(lk-rk); extra=sorted(rk-lk)
                raise Difference(f"{pointer or '/'}: object keys differ; missing={missing}, extra={extra}")
            for key in sorted(lk): walk(left[key],right[key],path+(str(key),))
        elif isinstance(left,list):
            if len(left)!=len(right): raise Difference(f"{pointer or '/'}: array length differs ({len(left)} vs {len(right)})")
            for index,(a,b) in enumerate(zip(left,right)): walk(a,b,path+(str(index),))
        elif left != right:
            raise Difference(f"{pointer or '/'}: values differ ({left!r} vs {right!r})")
    walk(expected,actual,())

def main() -> int:
    p=argparse.ArgumentParser()
    p.add_argument('expected',type=Path); p.add_argument('actual',type=Path)
    p.add_argument('--id-path',action='append',default=[]); p.add_argument('--volatile-path',action='append',default=[])
    a=p.parse_args()
    try:
        compare(json.loads(a.expected.read_text(encoding='utf-8')),json.loads(a.actual.read_text(encoding='utf-8')),id_paths=a.id_path,volatile_paths=a.volatile_path)
    except (OSError,json.JSONDecodeError,Difference) as exc:
        print(f"conformance difference: {exc}",file=sys.stderr); return 1
    print('Conformance values match under the declared path allow-list.')
    return 0
if __name__=='__main__': raise SystemExit(main())
