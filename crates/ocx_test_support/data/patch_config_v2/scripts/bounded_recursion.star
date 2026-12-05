# Reference matcher: recursion well inside the 16-frame call stack.
def depth(n):
    if n == 0:
        return 0
    return 1 + depth(n - 1)

def match(ctx):
    return yes() if depth(10) == 10 else no()
