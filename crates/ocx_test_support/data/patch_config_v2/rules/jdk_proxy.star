# Fixture matcher script for rules/valid.toml: matches JDK packages only.
def match(ctx):
    return ctx.package.identifier.endswith("/temurin")
