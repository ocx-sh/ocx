# Reference matcher: one pass over every annotation of the platform manifest.
def match(ctx):
    seen = 0
    for key, value in ctx.package.annotations.items():
        if key.startswith("org.example.") and value != "":
            seen += 1
    return yes() if seen >= 3 else no("fewer than three org.example annotations")
