#!/usr/bin/env python3
"""Inventário e gerador do catálogo de cores (crates/core-catalog/src/catalog.rs).

Dois passos separados:

  relatorio  Descoberta. Cruza o catálogo, o inventário
             (docs/ai-context/inventario-libretro.md), os metadados oficiais e
             os índices do Buildbot de Windows e Linux x64. Lista lançamentos
             novos, cores de um único alvo, variantes de plataformas já
             cobertas, pacotes sem metadados e entradas do inventário que
             ficaram desatualizadas. Não altera nenhum arquivo.
  gerar      Publicação. Imprime em Rust as entradas candidatas ao catálogo
             (cores de emulação com pacote nos dois alvos e sistema que o scan
             reconhece). As entradas são revisadas antes de entrar no catálogo.

Fontes oficiais:
  - libretro/libretro-core-info (.info de cada core);
  - índices do Buildbot: nightly/<os>/x86_64/latest/.index-extended;
  - crates/library-scan/src/systems.rs (pastas que o scan reconhece).

Uso:
  git clone --depth 1 https://github.com/libretro/libretro-core-info <dir>
  python scripts/gen_core_catalog.py relatorio --info <dir> > relatorio.md
  python scripts/gen_core_catalog.py relatorio --info <dir> --formato json
  python scripts/gen_core_catalog.py gerar --info <dir> > novos.rs

Para repetir um recorte sem rede, passe os índices baixados com
--indice-windows e --indice-linux.
"""

import argparse
import datetime
import hashlib
import json
import re
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CATALOG_RS = ROOT / "crates/core-catalog/src/catalog.rs"
SYSTEMS_RS = ROOT / "crates/library-scan/src/systems.rs"
INVENTORY_MD = ROOT / "docs/ai-context/inventario-libretro.md"
INDEX_URL = "https://buildbot.libretro.com/nightly/{}/x86_64/latest/.index-extended"
TARGETS = {"windows": "dll", "linux": "so"}

# IDs libretro podem ter maiúsculas, hífen e ponto (DoubleCherryGB_libretro,
# bsnes-jg_libretro, vitaquake2-rogue_libretro).
ID_RE = r"[A-Za-z0-9][A-Za-z0-9_.+-]*_libretro"

# Arquivos do Core Info que não descrevem um core.
INFO_IGNORED = {"00_example_libretro", "open-source-notices"}

# Cores que o `.info` descreve incompleto demais para o `gerar` classificar.
EXCLUDE = {
    "play_libretro": "PS2 em OpenGL, mas o .info não declara hw_render nem API",
    "mesen2_libretro": "nome de sistema gigante; os sistemas dele já têm cores no catálogo",
}

INVENTORY_SECTIONS = {
    "com_pacote": "## IDs publicados para desktop fora do catálogo",
    "sem_pacote": "## IDs oficiais sem pacote nos índices",
}


# --- leitura das fontes -------------------------------------------------------


def parse_info(path: Path) -> dict:
    info = {}
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        m = re.match(r'\s*([a-z_0-9]+)\s*=\s*"(.*)"\s*$', line)
        if m:
            info[m.group(1)] = m.group(2)
    return info


def load_infos(info_dir: Path) -> dict:
    infos = {}
    for path in sorted(info_dir.glob("*.info")):
        if path.stem in INFO_IGNORED or not re.fullmatch(ID_RE, path.stem):
            continue
        infos[path.stem] = parse_info(path)
    return infos


def info_revision(info_dir: Path) -> str:
    try:
        out = subprocess.run(
            ["git", "-C", str(info_dir), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            check=True,
        )
        return out.stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return "desconhecida"


def fetch_index(target: str, local: str | None) -> bytes:
    if local:
        return Path(local).read_bytes()
    req = urllib.request.Request(
        INDEX_URL.format(target), headers={"User-Agent": "reemu-core-inventory"}
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        return resp.read()


def parse_index(raw: bytes, ext: str) -> dict:
    """`.index-extended` → {id: data do pacote}. Linhas: `data crc arquivo`."""
    cores = {}
    for line in raw.decode("utf-8", errors="replace").splitlines():
        parts = line.split()
        if len(parts) != 3:
            continue
        m = re.fullmatch(rf"({ID_RE})\.{ext}\.zip", parts[2])
        if m:
            cores[m.group(1)] = parts[0]
    return cores


def catalog_ids() -> set:
    src = CATALOG_RS.read_text(encoding="utf-8")
    start = src.index("pub const CATALOG")
    end = src.index("\n];", start)
    return set(re.findall(rf'\b(?:sw|gl|vk)\(\s*"({ID_RE})"', src[start:end]))


def inventory_ids() -> dict:
    """Seção do inventário → IDs com tarefa aberta (`- [ ] `id``)."""
    found = {key: set() for key in INVENTORY_SECTIONS}
    if not INVENTORY_MD.exists():
        return found
    current = None
    for line in INVENTORY_MD.read_text(encoding="utf-8").splitlines():
        if line.startswith("## "):
            current = next(
                (k for k, h in INVENTORY_SECTIONS.items() if line.startswith(h)), None
            )
            continue
        m = re.match(rf"- \[ \] `({ID_RE})`", line)
        if current and m:
            found[current].add(m.group(1))
    return found


def scan_systems() -> dict:
    """Nome de pasta/banco libretro (minúsculo) → `system_id` do scan.

    Mesma tabela que o `library-scan` usa pra reconhecer a pasta das ROMs
    (`system_from_folder_name`), que já traz os nomes dos bancos libretro
    (`nintendo - super nintendo entertainment system`…).
    """
    src = SYSTEMS_RS.read_text(encoding="utf-8")
    fn = src[src.index("pub fn system_from_folder_name") : src.index("pub fn folder_only_exts")]
    table = {}
    for names, system_id in re.findall(r'((?:"[^"]+"\s*\|?\s*)+)=>\s*"([a-z0-9]+)"', fn):
        for name in re.findall(r'"([^"]+)"', names):
            table[name] = system_id
    return table


# --- classificação ------------------------------------------------------------


def render_class(info: dict):
    """`sw`/`gl`, ou `None` se o ReEmu não tem como rodar o core."""
    apis = [a.strip() for a in info.get("required_hw_api", "").split("|") if a.strip()]
    if any(re.match(r"OpenGL(?! ES)", a) for a in apis):
        return "gl"
    if apis or info.get("hw_render") == "true":
        # Só Vulkan/Direct3D/GLES, ou GPU sem dizer qual API — fora (doc 12).
        return None
    return "sw"


def graphics_label(info: dict) -> str:
    apis = info.get("required_hw_api", "").strip()
    if apis:
        return apis
    if info.get("hw_render") == "true":
        return "hardware, API não declarada"
    return "software" if info else "?"


def scan_system_ids(info: dict, table: dict) -> set:
    dbs = info.get("database", "").split("|")
    return {table[d.strip().lower()] for d in dbs if d.strip().lower() in table}


def system_label(info: dict) -> str:
    """`Sega - Saturn (Yabause)` → `Sega Saturn`, igual ao padrão libretro."""
    label = info.get("display_name", "").split(" (", 1)[0].replace(" - ", " ").strip()
    return label or info.get("systemname", "?")


def is_arcade(info: dict) -> bool:
    db = info.get("database", "") + " " + info.get("systemname", "")
    return bool(re.search(r"\b(Arcade|MAME|FBNeo|FB Alpha)\b", db))


def rust_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def target_label(core_id: str, indexes: dict) -> str:
    have = [t for t in TARGETS if core_id in indexes[t]]
    if len(have) == len(TARGETS):
        return "Windows e Linux x64"
    if have:
        return f"só {have[0].capitalize()} x64"
    return "sem pacote"


# --- relatório ----------------------------------------------------------------


def build_report(args) -> dict:
    info_dir = Path(args.info)
    infos = load_infos(info_dir)
    raw = {t: fetch_index(t, getattr(args, f"indice_{t}")) for t in TARGETS}
    indexes = {t: parse_index(raw[t], ext) for t, ext in TARGETS.items()}
    catalog = catalog_ids()
    inventory = inventory_ids()

    packaged = set(indexes["windows"]) | set(indexes["linux"])
    universe = packaged | set(infos)
    missing = sorted(packaged - catalog, key=str.lower)
    covered_systems = {
        infos[c].get("systemname", "").lower() for c in catalog if c in infos
    } - {""}

    def describe(core_id: str) -> dict:
        info = infos.get(core_id, {})
        return {
            "id": core_id,
            "alvo": target_label(core_id, indexes),
            "categoria": info.get("categories", "?"),
            "sistema": info.get("systemname", "?"),
            "versao": info.get("display_version", "?"),
            "licenca": info.get("license", "?"),
            "grafico": graphics_label(info),
            "sem_conteudo": info.get("supports_no_game", "?"),
            "extensoes": info.get("supported_extensions", ""),
            "variante": info.get("systemname", "").lower() in covered_systems,
            "tem_info": bool(info),
            "no_inventario": core_id in inventory["com_pacote"],
        }

    listed = inventory["com_pacote"] | inventory["sem_pacote"]
    return {
        "data": datetime.date.today().isoformat(),
        "core_info": {"diretorio": str(info_dir), "revisao": info_revision(info_dir)},
        "indices": {
            t: {
                "url": INDEX_URL.format(t),
                "ids": len(indexes[t]),
                "sha256": hashlib.sha256(raw[t]).hexdigest(),
            }
            for t in TARGETS
        },
        "totais": {
            "uniao": len(universe),
            "com_pacote": len(packaged),
            "no_catalogo": len(catalog & packaged),
            "faltando": len(missing),
            "faltando_dois_alvos": sum(
                1 for c in missing if all(c in indexes[t] for t in TARGETS)
            ),
            "sem_pacote": len(set(infos) - packaged - catalog),
        },
        "faltando": [describe(c) for c in missing],
        "novos": [describe(c) for c in missing if c not in listed],
        "sem_info": [describe(c) for c in missing if c not in infos],
        "catalogo_fora_de_alvo": [
            {"id": c, "alvo": target_label(c, indexes)}
            for c in sorted(catalog, key=str.lower)
            if not all(c in indexes[t] for t in TARGETS)
        ],
        "inventario_desatualizado": {
            "ja_no_catalogo": sorted(listed & catalog, key=str.lower),
            "ganharam_pacote": sorted(inventory["sem_pacote"] & packaged, key=str.lower),
            "perderam_pacote": sorted(inventory["com_pacote"] - packaged, key=str.lower),
        },
    }


def md_list(items, fmt) -> list:
    return [fmt(i) for i in items] if items else ["- Nenhum."]


def render_markdown(r: dict) -> str:
    t = r["totais"]
    lines = [
        f"# Relatório de diferenças de cores libretro — {r['data']}",
        "",
        "## Fontes",
        "",
        f"- Core Info: revisão `{r['core_info']['revisao']}`.",
    ]
    for target, idx in r["indices"].items():
        lines.append(
            f"- {target.capitalize()} x64: {idx['ids']} IDs. SHA-256 `{idx['sha256']}`. [Índice]({idx['url']})"
        )
    lines += [
        "",
        "## Totais",
        "",
        f"- **{t['uniao']} IDs** na união dos metadados e dos dois índices.",
        f"- **{t['com_pacote']} IDs com pacote desktop**: {t['no_catalogo']} no catálogo e "
        f"{t['faltando']} faltando, dos quais {t['faltando_dois_alvos']} nos dois índices.",
        f"- **{t['sem_pacote']} IDs** dos metadados sem pacote nos dois índices.",
        "",
        "## Lançamentos novos fora do inventário",
        "",
    ]

    def core_line(c):
        extra = " Sem arquivo `.info`." if not c["tem_info"] else ""
        var = " Variante de sistema já coberto." if c["variante"] else ""
        return (
            f"- `{c['id']}` — {c['sistema']}. {c['alvo']}. Categoria {c['categoria']}, "
            f"gráfico {c['grafico']}, versão {c['versao']}, licença {c['licenca']}.{var}{extra}"
        )

    lines += md_list(r["novos"], core_line)
    lines += ["", "## Pacotes sem metadados no Core Info", ""]
    lines += md_list(r["sem_info"], lambda c: f"- `{c['id']}` — {c['alvo']}.")
    lines += ["", "## Cores do catálogo fora de algum índice", ""]
    lines += md_list(r["catalogo_fora_de_alvo"], lambda c: f"- `{c['id']}` — {c['alvo']}.")

    d = r["inventario_desatualizado"]
    lines += ["", "## Inventário desatualizado", ""]
    stale = (
        [f"- `{c}` já está no catálogo." for c in d["ja_no_catalogo"]]
        + [f"- `{c}` ganhou pacote e está na lista sem pacote." for c in d["ganharam_pacote"]]
        + [f"- `{c}` saiu dos índices e está na lista com pacote." for c in d["perderam_pacote"]]
    )
    lines += stale or ["- Nenhum."]

    lines += [
        "",
        f"## Faltando no catálogo ({t['faltando']})",
        "",
        "| Core | Alvo | Categoria | Sistema | Gráfico | Sem conteúdo | Variante |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for c in r["faltando"]:
        lines.append(
            f"| `{c['id']}` | {c['alvo']} | {c['categoria']} | {c['sistema']} | "
            f"{c['grafico']} | {c['sem_conteudo']} | {'sim' if c['variante'] else 'não'} |"
        )
    return "\n".join(lines) + "\n"


def cmd_relatorio(args):
    report = build_report(args)
    if args.formato == "json":
        print(json.dumps(report, ensure_ascii=False, indent=2))
    else:
        print(render_markdown(report), end="")


# --- geração das entradas -----------------------------------------------------


def cmd_gerar(args):
    infos = load_infos(Path(args.info))
    indexes = {
        t: set(parse_index(fetch_index(t, getattr(args, f"indice_{t}")), ext))
        for t, ext in TARGETS.items()
    }
    have = catalog_ids()
    table = scan_systems()

    skipped = {}
    out = []
    for core_id, info in infos.items():
        if core_id in have:
            continue
        why = None
        if core_id in EXCLUDE:
            why = "exclusão manual"
        elif info.get("categories", "") not in ("Emulator", "Game"):
            # "Game" entra só por causa do filtro de sistema abaixo (na
            # prática: ScummVM); os demais "Game" não têm sistema no scan.
            why = "não é emulador"
        elif not all(core_id in indexes[t] for t in TARGETS):
            why = "fora do buildbot Linux+Windows"
        elif not scan_system_ids(info, table) and not is_arcade(info):
            why = "sistema que o scan não reconhece"
        elif render_class(info) is None:
            why = "API gráfica sem suporte"
        if why:
            skipped.setdefault(why, []).append(core_id)
            continue
        kind = render_class(info)
        name = info.get("corename") or info.get("display_name") or core_id
        system = system_label(info)
        license_ = (info.get("license") or "?").split("|")[0].strip()[:40]
        out.append((system, name, core_id, kind, license_))

    out.sort(key=lambda e: (e[0].lower(), e[1].lower()))
    print("    // --- gerados por scripts/gen_core_catalog.py (libretro-core-info) ---")
    for system, name, core_id, kind, license_ in out:
        print(f"    {kind}({rust_str(core_id)}, {rust_str(name)}, {rust_str(system)}, {rust_str(license_)}),")

    print(f"\n{len(out)} cores novos; já no catálogo: {len(have)}", file=sys.stderr)
    for why, ids in sorted(skipped.items(), key=lambda kv: -len(kv[1])):
        print(f"  descartados ({why}): {len(ids)}", file=sys.stderr)
        if why in ("API gráfica sem suporte", "exclusão manual"):
            print("    " + " ".join(ids), file=sys.stderr)


def main():
    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure:
            reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    sub = parser.add_subparsers(dest="comando", required=True)
    for name, func, help_ in (
        ("relatorio", cmd_relatorio, "relatório de diferenças, sem alterar arquivos"),
        ("gerar", cmd_gerar, "entradas Rust candidatas ao catálogo"),
    ):
        p = sub.add_parser(name, help=help_)
        p.add_argument("--info", required=True, help="clone do libretro-core-info")
        p.add_argument("--indice-windows", help="arquivo .index-extended do Windows x64")
        p.add_argument("--indice-linux", help="arquivo .index-extended do Linux x64")
        if name == "relatorio":
            p.add_argument("--formato", choices=("md", "json"), default="md")
        p.set_defaults(func=func)
    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
