# Reference matcher: one string test, no loop.
def match(ctx):
    if ctx.package.identifier.startswith("ghcr.io/acme/"):
        return yes()
    return no("not an acme package")
