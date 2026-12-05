def chat_history_load():
    pass


with start_as_current_span(f"chat {m}"):
    span.set_attribute("gen_ai.operation.name", "chat")
    if capture_content():
        span.set_attribute("gen_ai.input.messages", m)
gen_ai.conversation.id = conv.stored_id
