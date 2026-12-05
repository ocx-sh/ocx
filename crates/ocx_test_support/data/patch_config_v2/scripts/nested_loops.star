# Reference matcher: the largest reference script, a 40 x 40 comparison grid.
def match(ctx):
    keys = sorted(ctx.package.annotations.keys())
    hits = 0
    for i in range(40):
        for j in range(40):
            if (i + j) % 7 == 0:
                hits += 1
    return yes() if hits > 0 and len(keys) >= 0 else no()
