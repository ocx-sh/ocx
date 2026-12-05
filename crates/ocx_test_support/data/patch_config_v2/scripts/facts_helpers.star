# Reference matcher: helper functions and a fact lookup.
def tier(ctx):
    return ctx.facts.get("tier", "none")

def allowed(name):
    return name in ["gold", "silver"]

def match(ctx):
    return yes() if allowed(tier(ctx)) else no()
