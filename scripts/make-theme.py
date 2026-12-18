#!/usr/bin/env python3
"""Writes Neko's colour theme files (apps/neko/themes/<family>.json) from each family's published palette.

    python3 scripts/make-theme.py            writes every family and prints each shade it had to move to keep House's contrast rules
    python3 scripts/make-theme.py --check    writes nothing; fails if a file on disk is not what this script makes

A family file is House's own file (apps/neko/themes/neko.json: the same base, type scale, roles, components and numbers) with
its colours replaced: the family's light variant in `modes.light`, its dark variant in `modes.dark`. The two modes share one set
of ramps, so each variant's colours sit on their own steps (a light variant's paper on neutral 25, a dark variant's on 975, and so
on); a step no role reads is filled in between its neighbours. Words are held to the rules in docs/knowledge/design.md ("Contrast"):
an ink that falls under 4.55:1 on any surface it is drawn on is mixed toward the ink (a quiet ink) or toward black or white (a hue),
in 2 percent steps, until it reaches it. Each such move is printed, and listed in docs/knowledge/design.md.

The palettes are Catppuccin (MIT), Gruvbox (MIT/X11), Rose Pine (MIT), Solarized (MIT), Tokyo Night (MIT), Nord (MIT) and
Neutral (Neko's own); THIRD_PARTY_LICENSES/ and NOTICE name them.
"""
import colorsys, copy, json, os, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
THEMES = os.path.join(ROOT, "apps", "neko", "themes")
MIN = 4.55  # the test asks 4.5; the margin is for rounding

# ---- colour arithmetic -------------------------------------------------------------------------------------------------------------


def rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def hexs(c):
    return "#%02x%02x%02x" % tuple(max(0, min(255, round(v))) for v in c)


def mix(a, b, t):
    a, b = rgb(a), rgb(b)
    return hexs([x + (y - x) * t for x, y in zip(a, b)])


def over(under, top, alpha):
    return mix(under, top, alpha)


def lum(h):
    def f(v):
        v /= 255
        return v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4
    r, g, b = (f(v) for v in rgb(h))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    la, lb = lum(a), lum(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def worst(c, bgs):
    return min(contrast(c, b) for b in bgs)


MOVES = []


def shade(c, dl):
    """`c` with its HLS lightness moved by `dl` (hue and saturation kept, so a lifted red is still red)."""
    h, l, s = colorsys.rgb_to_hls(*(v / 255 for v in rgb(c)))
    r, g, b = colorsys.hls_to_rgb(h, max(0.0, min(1.0, l + dl)), s)
    return hexs((r * 255, g * 255, b * 255))


def lift_hue(name, c, sign, bgs, need=MIN):
    """A hue taken lighter (sign +1) or darker (-1) in 1 percent steps of lightness until it reads on every one of `bgs`."""
    d = 0.0
    while worst(shade(c, sign * d), bgs) < need and d < 1.0:
        d += 0.01
    out = shade(c, sign * d)
    if d > 0:
        MOVES.append(f"{name}: {c} -> {out} ({'lighter' if sign > 0 else 'darker'} by {round(d * 100)} points of lightness)")
    return out


def lift(name, c, toward, bgs, need=MIN):
    """`c`, mixed toward `toward` in 2 percent steps until it reads on every one of `bgs`."""
    t = 0.0
    while worst(mix(c, toward, t), bgs) < need and t < 1.0:
        t += 0.02
    out = mix(c, toward, t)
    if t > 0:
        MOVES.append(f"{name}: {c} -> {out} ({round(t * 100)}% toward {toward})")
    return out


# ---- the palettes ------------------------------------------------------------------------------------------------------------------
# Each variant names the colours the roles take. page: the paper (light) or the window's ground (dark); surface: the colour a code block
# and a slab sit on; floating: menus; secondary: the raised material; ink, ink2, ink3: the three inks; accent: the identity colour;
# red, green, yellow, blue: the four meanings (danger, success, warning, info).

BLACK, WHITE = "#000000", "#ffffff"

CATPPUCCIN = {
    "title": "Catppuccin",
    "light": dict(name="Latte", page="#eff1f5", surface="#e6e9ef", floating=None, ink="#4c4f69", ink2="#5c5f77", ink3="#6c6f85",
                  accent="#8839ef", red="#d20f39", green="#40a02b", yellow="#df8e1d", blue="#1e66f5"),
    "dark": dict(name="Mocha", page="#11111b", surface="#181825", floating="#313244", secondary="#313244", ink="#cdd6f4", ink2="#bac2de",
                 ink3="#a6adc8", accent="#cba6f7", red="#f38ba8", green="#a6e3a1", yellow="#f9e2af", blue="#89b4fa"),
}
GRUVBOX = {
    "title": "Gruvbox",
    "light": dict(name="Light", page="#fbf1c7", surface="#f2e5bc", floating=None, ink="#3c3836", ink2="#504945", ink3="#665c54",
                  accent="#076678", red="#9d0006", green="#79740e", yellow="#b57614", blue="#458588"),
    "dark": dict(name="Dark", page="#1d2021", surface="#282828", floating="#3c3836", secondary="#3c3836", ink="#ebdbb2", ink2="#d5c4a1",
                 ink3="#bdae93", accent="#83a598", red="#fb4934", green="#b8bb26", yellow="#fabd2f", blue="#83a598"),
}
ROSE_PINE = {
    "title": "Rosé Pine",
    "light": dict(name="Dawn", page="#faf4ed", surface="#f2e9e1", floating="#fffaf3", ink="#464261", ink2="#797593", ink3="#9893a5",
                  accent="#907aa9", red="#b4637a", green="#56949f", yellow="#ea9d34", blue="#286983"),
    "dark": dict(name="Main", page="#191724", surface="#1f1d2e", floating="#26233a", secondary="#26233a", ink="#e0def4", ink2="#908caa",
                 ink3="#6e6a86", accent="#c4a7e7", red="#eb6f92", green="#9ccfd8", yellow="#f6c177", blue="#31748f"),
}
SOLARIZED = {
    "title": "Solarized",
    "light": dict(name="Light", page="#fdf6e3", surface="#eee8d5", floating=None, ink="#073642", ink2="#586e75", ink3="#657b83",
                  accent="#268bd2", red="#dc322f", green="#859900", yellow="#b58900", blue="#268bd2"),
    "dark": dict(name="Dark", page="#001f28", surface="#002b36", floating="#073642", secondary="#073642", ink="#eee8d5", ink2="#93a1a1",
                 ink3="#839496", accent="#268bd2", red="#dc322f", green="#859900", yellow="#b58900", blue="#268bd2"),
}
TOKYO_NIGHT = {
    "title": "Tokyo Night",
    "light": dict(name="Day", page="#e6e7ed", surface="#d6d8df", floating=None, ink="#343b59", ink2=None, ink3="#707280",
                  accent="#2959aa", red="#8c4351", green="#33635c", yellow="#8f5e15", blue="#2959aa"),
    "dark": dict(name="Night", page="#16161e", surface="#1a1b26", floating="#292e42", secondary="#292e42", ink="#a9b1d6", ink2=None,
                 ink3="#787c99", accent="#7aa2f7", red="#f7768e", green="#73daca", yellow="#e0af68", blue="#7aa2f7"),
}
NORD = {
    "title": "Nord",
    "light": dict(name="Snow Storm", page="#eceff4", surface="#e5e9f0", floating=None, ink="#2e3440", ink2="#3b4252", ink3="#4c566a",
                  accent="#5e81ac", red="#bf616a", green="#a3be8c", yellow="#ebcb8b", blue="#5e81ac"),
    "dark": dict(name="Polar Night", page="#2e3440", surface="#2e3440", floating="#434c5e", secondary="#3b4252", ink="#e5e9f0", ink2="#d8dee9",
                 ink3="#aeb6c5", accent="#88c0d0", red="#bf616a", green="#a3be8c", yellow="#ebcb8b", blue="#81a1c1"),
}
NEUTRAL = {
    "title": "Neutral",
    "light": dict(name="Light", page="#ffffff", surface="#f2f2f2", floating=None, ink="#262626", ink2="#4d4d4d", ink3="#686868",
                  accent="#346bf1", red="#e6293f", green="#00af6f", yellow="#e19b1b", blue="#0083e0"),
    "dark": dict(name="Dark", page="#111111", surface="#161616", floating="#262626", secondary="#262626", ink="#f5f5f5", ink2="#a3a3a3",
                 ink3="#838383", accent="#346bf1", red="#e5484d", green="#4cc38a", yellow="#e0a042", blue="#2393f1"),
}
FAMILIES = {"catppuccin": CATPPUCCIN, "gruvbox": GRUVBOX, "rose-pine": ROSE_PINE, "solarized": SOLARIZED, "tokyo-night": TOKYO_NIGHT,
            "nord": NORD, "neutral": NEUTRAL}

# ---- one variant's resolved colours ------------------------------------------------------------------------------------------------


def surfaces(v, dark):
    """The surfaces words are drawn on, as the app paints them (sidebar::panel_bg, view::raised_fill, the wells and the selected row)."""
    page, surface, ink = v["page"], v["surface"], v["ink"]
    if dark:
        panel = mix(page, WHITE, 0.088)
        raised = mix(surface, WHITE, 0.105)
        well = over(page, ink, 0.055)
        selected = over(panel, ink, 0.08)
        well_card = over(panel, ink, 0.055)
        wash = mix(panel, WHITE, 0.09)  # a cat's wash: the card moved a fixed step toward the cat's ground, the worst a lighter one
        return [page, surface, panel, raised, well, selected, well_card, v["floating"], wash]
    panel = mix(page, surface, 0.35)
    raised = v["floating"]
    well = over(page, ink, 0.045)
    selected = over(panel, ink, 0.065)
    well_card = over(panel, ink, 0.045)
    wash = mix(panel, BLACK, 0.09)  # likewise, the worst a darker one
    return [page, surface, panel, raised, well, selected, well_card, wash]


def resolve(family, v, dark):
    """The variant with every colour the roles read, the words' inks moved where a rule needs it."""
    v = dict(v)
    tag = f"{family}/{v['name']}"
    if not dark and not v.get("floating"):
        v["floating"] = mix(v["page"], WHITE, 0.6)
    if dark and not v.get("secondary"):
        v["secondary"] = v["floating"]
    if v.get("ink2") is None:
        v["ink2"] = mix(v["ink"], v["ink3"], 0.5)
    bgs = surfaces(v, dark)
    v["bgs"] = bgs
    v["ink2"] = lift(f"{tag} second ink", v["ink2"], v["ink"], bgs)
    v["ink3"] = lift(f"{tag} third ink", v["ink3"], v["ink"], bgs)
    toward = WHITE if dark else BLACK
    hues = {}
    for key, role in (("accent", "identity"), ("red", "danger"), ("green", "success"), ("yellow", "warning"), ("blue", "info")):
        raw = v[key]
        fg = lift_hue(f"{tag} {role} ink", raw, 1 if dark else -1, bgs)
        # The text on a solid colour: the best of the family's own paper (or ground) and black. The solid moves, hue kept, until that
        # text reads on it (4.5); the identity colour's solid also moves until its ring reads on every surface (3:1, with a margin).
        on_options = [v["page"] if dark else v["floating"], BLACK]
        solid = raw
        for step in range(101):
            on = max(on_options, key=lambda o: contrast(o, solid))
            if contrast(on, solid) >= 4.5 and (key != "accent" or worst(solid, bgs) >= 3.2):
                break
            # Light text wants a darker solid, dark text a lighter one; the ring wants it toward the ink.
            solid = shade(raw, (-1 if lum(on) > 0.4 else 1) * step * 0.01) if key != "accent" else shade(raw, (1 if dark else -1) * step * 0.01)
        if solid != raw:
            MOVES.append(f"{tag} {role} solid: {raw} -> {solid}")
        hues[key] = dict(raw=raw, fg=fg, solid=solid, on=max(on_options, key=lambda o: contrast(o, solid)))
    v["hues"] = hues
    return v


# ---- the file ----------------------------------------------------------------------------------------------------------------------

NEUTRAL_STEPS = ["0", "25", "50", "100", "150", "200", "300", "400", "500", "600", "700", "750", "800", "850", "900", "925", "950", "975", "1000"]
HUE_STEPS = ["50", "100", "200", "300", "400", "500", "600", "700", "800", "900", "950"]


def fill(known, steps):
    """Every step of a ramp: the steps given, the rest between their neighbours."""
    out = dict(known)
    have = sorted((float(s), c) for s, c in known.items())
    for s in steps:
        if s in out:
            continue
        x = float(s)
        lo = max((h for h in have if h[0] < x), default=have[0])
        hi = min((h for h in have if h[0] > x), default=have[-1])
        t = 0.0 if hi[0] == lo[0] else (x - lo[0]) / (hi[0] - lo[0])
        out[s] = mix(lo[1], hi[1], t)
    return {s: out[s] for s in steps}


def build(key, fam):
    light = resolve(key, fam["light"], False)
    dark = resolve(key, fam["dark"], True)
    # Neutral ramp: light colours on the steps a light House uses, dark on a dark House's.
    n = {
        "0": light["floating"], "25": light["page"], "100": light["surface"], "925": light["ink"], "700": light["ink2"], "600": light["ink3"],
        "975": dark["page"], "950": dark["surface"], "900": dark["floating"], "850": dark["secondary"], "50": dark["ink"],
        "300": dark["ink2"], "400": dark["ink3"], "1000": BLACK,
    }
    ramps = {"neutral": fill(n, NEUTRAL_STEPS)}
    for key_, ramp in (("blue", "blue"), ("green", "green"), ("yellow", "amber"), ("red", "red"), ("accent", "identity")):
        L, D = light["hues"][key_], dark["hues"][key_]
        known = {"500": L["raw"], "600": L["solid"], "700": L["fg"], "400": D["raw"], "300": D["fg"], "800": mix(L["fg"], BLACK, 0.25),
                 "50": mix(L["raw"], WHITE, 0.92), "950": mix(L["fg"], BLACK, 0.6)}
        # The dark solid sits on 400 (the raw colour) unless it had to move; then on 200.
        if D["solid"] != D["raw"]:
            known["200"] = D["solid"]
        ramps[ramp] = fill(known, HUE_STEPS)
    return light, dark, ramps


def make(key, fam, template):
    light, dark, ramps = build(key, fam)
    f = copy.deepcopy(template)
    f["name"] = key
    f["description"] = (f"{fam['title']} ({fam['light']['name']} in light, {fam['dark']['name']} in dark) in House's structure: the same type scale, density, "
                        "radius, corners, Figtree, flat surfaces and scrim, with the family's own published colours. Made by scripts/make-theme.py.")
    for r, steps in ramps.items():
        for s, c in steps.items():
            f["color"][r][s]["$value"] = c

    def find(h, ramp):
        # The step of `ramp` holding exactly `h`, preferring the one the role would read.
        for s, c in ramps[ramp].items():
            if c == h:
                return f"{{{ramp}.{s}}}"
        raise KeyError((h, ramp))

    def alias(ramp, step, alpha=None):
        return f"{{{ramp}.{step}}}" + (f" / {alpha}" if alpha is not None else "")

    def modes(which, v, dark_):
        m = f["modes"][which]
        role = m["role"]
        ink, page = alias("neutral", "50" if dark_ else "925"), alias("neutral", "975" if dark_ else "25")
        ink_step = "50" if dark_ else "925"
        wash = lambda a: alias("neutral", ink_step, a)

        def set_(node, val):
            node["$value"] = val

        set_(role["page"]["bg"], page); set_(role["page"]["fg"], ink)
        set_(role["surface"]["bg"], alias("neutral", "950" if dark_ else "100")); set_(role["surface"]["fg"], ink)
        set_(role["floating"]["bg"], alias("neutral", "900" if dark_ else "0")); set_(role["floating"]["fg"], ink)
        set_(role["muted"]["bg"], wash(0.06 if dark_ else 0.05)); set_(role["muted"]["fg"], alias("neutral", "300" if dark_ else "700"))
        set_(role["subtle"]["bg"], wash(0.04 if dark_ else 0.03)); set_(role["subtle"]["fg"], alias("neutral", "400" if dark_ else "600"))
        set_(role["primary"]["bg"], ink); set_(role["primary"]["fg"], page)
        set_(role["secondary"]["bg"], alias("neutral", "850" if dark_ else "100")); set_(role["secondary"]["fg"], ink)
        set_(role["input"]["bg"], wash(0.055 if dark_ else 0.045)); set_(role["input"]["fg"], ink)
        tint, fg, solid = ("400", "300", "400") if dark_ else ("500", "700", "600")
        if v["hues"]["accent"]["solid"] != v["hues"]["accent"]["raw"] and dark_:
            solid = "200"
        a_alpha = 0.16 if dark_ else 0.12
        set_(role["accent"]["bg"], alias("identity", tint if dark_ else "600", a_alpha)); set_(role["accent"]["fg"], alias("identity", fg))
        for rname, ramp, hue in (("info", "blue", "blue"), ("identity", "identity", "accent"), ("success", "green", "green"), ("warning", "amber", "yellow"),
                                 ("danger", "red", "red")):
            h = v["hues"][hue]
            sol = "200" if (dark_ and h["solid"] != h["raw"]) else solid
            alpha = 0.16 if dark_ else {"info": 0.13, "identity": 0.13, "success": 0.14, "warning": 0.16, "danger": 0.13}[rname]
            set_(role[rname]["bg"], alias(ramp, tint, alpha)); set_(role[rname]["fg"], alias(ramp, fg))
            set_(role[rname]["solid"], alias(ramp, sol))
            on = h["on"]
            # The text on a solid colour: a step of the neutral ramp that holds it.
            on_step = ("1000" if on == BLACK else "975") if dark_ else ("1000" if on == BLACK else "0")
            set_(role[rname]["on-solid"], alias("neutral", on_step))
        role["line"]["$value"] = wash(0.09 if dark_ else 0.10)
        ring_step = "200" if dark_ and v["hues"]["accent"]["solid"] != v["hues"]["accent"]["raw"] else ("400" if dark_ else "600")
        role["ring"]["$value"] = alias("identity", ring_step)
        c = m["component"]
        top = alias("neutral", "850" if dark_ else "0")
        set_(c["raised-top"], top); set_(c["raised-bottom"], top)
        set_(c["raised-edge"], wash(0.08) if dark_ else alias("neutral", "0", 0.92))
        set_(c["ink-top"], ink); set_(c["ink-bottom"], ink)
        set_(c["ink-rim"], wash(0.35) if dark_ else alias("neutral", "1000", 0.48))
        set_(c["ink-edge"], ink if dark_ else alias("neutral", "0", 0.18))
        set_(c["well-shadow"], alias("neutral", "1000", 0.4 if dark_ else 0.11))
        set_(c["thumb"], alias("neutral", "300") if dark_ else alias("neutral", "0"))
        set_(c["float-ring"], wash(0.1) if dark_ else alias("neutral", "1000", 0.06))
        set_(c["shade"], alias("neutral", "1000"))

    modes("light", light, False)
    modes("dark", dark, True)
    return f


def main():
    template = json.load(open(os.path.join(THEMES, "neko.json")))
    check = "--check" in sys.argv
    bad = []
    for key, fam in FAMILIES.items():
        MOVES.clear()
        f = make(key, fam, template)
        text = json.dumps(f, indent=2, ensure_ascii=False) + "\n"
        path = os.path.join(THEMES, f"{key}.json")
        print(f"== {fam['title']}: {len(MOVES)} shades moved")
        for m in MOVES:
            print("   ", m)
        if check:
            if not os.path.exists(path) or open(path).read() != text:
                bad.append(path)
        else:
            open(path, "w").write(text)
    if bad:
        print("out of date:", *bad, sep="\n  ")
        sys.exit(1)


main()
