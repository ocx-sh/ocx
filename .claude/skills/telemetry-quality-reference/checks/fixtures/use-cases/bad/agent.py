gen_ai.system = "openai"
with start_as_current_span(f"chat {m}"):
    span.set_attribute("gen_ai.input.messages", m)
gen_ai.conversation.id = str(uuid.uuid4())
counter.add(1, {"test.case.name": n})
