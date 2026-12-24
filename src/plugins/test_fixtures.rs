use std::{fs, path::Path};

pub(crate) fn install_kanban_fixture(config_dir: &Path) {
    let dir = config_dir.join("plugins/kanban");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        r#"
version = 2
id = "official.kanban"
name = "Kanban"
entry = "main.lua"
permissions = ["vault.read", "editor.write"]

[[templates]]
id = "board"
name = "Kanban board"
default_folder = "Boards"
starter = "board.md"

[[views]]
id = "board"
name = "Kanban"
placement = "page"
template = "board"
handler = "render_board"
"#,
    )
    .unwrap();
    fs::write(dir.join("board.md"), "## To do\n\n## Doing\n\n## Done\n").unwrap();
    fs::write(
        dir.join("main.lua"),
        r###"
local function split_lines_raw(text)
    local out = {}
    local normalized = text:gsub("\r\n", "\n")
    local pos = 1
    while true do
        local nl = normalized:find("\n", pos, true)
        if not nl then
            local tail = normalized:sub(pos)
            if tail ~= "" then table.insert(out, tail) end
            break
        end
        table.insert(out, normalized:sub(pos, nl - 1))
        pos = nl + 1
    end
    return out
end

local function join_lines(lines)
    if #lines == 0 then return "" end
    return table.concat(lines, "\n") .. "\n"
end

local function parse_board(text)
    local lines = split_lines_raw(text)
    local cols = {}
    local cur = nil
    for i, line in ipairs(lines) do
        local heading = line:match("^## (.+)$")
        if heading then
            cur = { id = tostring(#cols + 1), heading_line = i, last_card_line = i, title = heading, cards = {} }
            table.insert(cols, cur)
        elseif cur then
            local mark, title = line:match("^%- %[([ xX])%] (.*)$")
            if mark then
                local card = {
                    id = tostring(i),
                    line = i,
                    title = title,
                    edit_text = title,
                    checked = (mark == "x" or mark == "X"),
                }
                if lines[i + 1] and lines[i + 1]:match("^  %S") then
                    card.detail = lines[i + 1]:sub(3)
                end
                table.insert(cur.cards, card)
                cur.last_card_line = card.detail and (i + 1) or i
            end
        end
    end
    return lines, cols
end

function render_board()
    local _, cols = parse_board(stwdiu.document.text)
    return stwdiu.ui.kanban(cols, { id = stwdiu.document.path, on_change = "change" })
end

function on_action(action, payload)
    if action ~= "change" or not payload then return end
    local ev = stwdiu.json.decode(payload)
    if not ev or not ev.kind then return end
    local lines, cols = parse_board(stwdiu.document.text)

    local function find_col(col_id)
        for _, c in ipairs(cols) do
            if c.id == tostring(col_id) then return c end
        end
        return nil
    end

    local function find_card(card_id)
        for _, c in ipairs(cols) do
            for idx, card in ipairs(c.cards) do
                if card.id == tostring(card_id) then return c, idx, card end
            end
        end
        return nil, nil, nil
    end

    if ev.kind == "add_card" then
        local col = find_col(ev.column)
        if not col then return end
        table.insert(lines, col.last_card_line + 1, "- [ ] " .. tostring(ev.title or ""))
        stwdiu.editor.set_text(join_lines(lines))
    elseif ev.kind == "edit_card" then
        local _, _, card = find_card(ev.card)
        if not card then return end
        local mark = card.checked and "x" or " "
        lines[card.line] = "- [" .. mark .. "] " .. tostring(ev.title or "")
        local has_detail = lines[card.line + 1] and lines[card.line + 1]:match("^  %S")
        local next_detail = ev.detail and stwdiu.text.trim(tostring(ev.detail)) or ""
        if next_detail ~= "" then
            if has_detail then
                lines[card.line + 1] = "  " .. next_detail
            else
                table.insert(lines, card.line + 1, "  " .. next_detail)
            end
        elseif has_detail then
            table.remove(lines, card.line + 1)
        end
        stwdiu.editor.set_text(join_lines(lines))
    elseif ev.kind == "toggle_card" then
        local _, _, card = find_card(ev.card)
        if not card then return end
        local mark = card.checked and " " or "x"
        lines[card.line] = "- [" .. mark .. "] " .. card.title
        stwdiu.editor.set_text(join_lines(lines))
    elseif ev.kind == "delete_card" then
        local _, _, card = find_card(ev.card)
        if not card then return end
        if lines[card.line + 1] and lines[card.line + 1]:match("^  %S") then
            table.remove(lines, card.line + 1)
        end
        table.remove(lines, card.line)
        stwdiu.editor.set_text(join_lines(lines))
    elseif ev.kind == "move_card" then
        local _, _, card = find_card(ev.card)
        if not card then return end
        local mark = card.checked and "x" or " "
        local entry = "- [" .. mark .. "] " .. card.title
        local detail = card.detail and ("  " .. card.detail) or nil
        if detail and lines[card.line + 1] and lines[card.line + 1]:match("^  %S") then
            table.remove(lines, card.line + 1)
        end
        table.remove(lines, card.line)
        local _, updated_cols = parse_board(join_lines(lines))
        local dest = nil
        for _, c in ipairs(updated_cols) do
            if c.id == tostring(ev.column) then dest = c; break end
        end
        if not dest then return end
        local idx = tonumber(ev.index) or #dest.cards
        if idx < 0 then idx = 0 end
        if idx > #dest.cards then idx = #dest.cards end
        local insert_at = dest.heading_line + 1
        if idx > 0 then
            local prev = dest.cards[idx]
            insert_at = prev.line + (prev.detail and 2 or 1)
        end
        if detail then
            table.insert(lines, insert_at, detail)
        end
        table.insert(lines, insert_at, entry)
        stwdiu.editor.set_text(join_lines(lines))
    elseif ev.kind == "edit_column" then
        local col = find_col(ev.column)
        if not col then return end
        lines[col.heading_line] = "## " .. tostring(ev.title or "")
        stwdiu.editor.set_text(join_lines(lines))
    elseif ev.kind == "add_column" then
        table.insert(lines, "")
        table.insert(lines, "## " .. tostring(ev.title or ""))
        stwdiu.editor.set_text(join_lines(lines))
    elseif ev.kind == "delete_column" then
        local col = find_col(ev.column)
        if not col or #col.cards > 0 then return end
        table.remove(lines, col.heading_line)
        stwdiu.editor.set_text(join_lines(lines))
    end
end
"###,
    )
    .unwrap();
}

pub(crate) fn install_canvas_fixture(config_dir: &Path) {
    let dir = config_dir.join("plugins/canvas");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        r#"
version = 2
id = "official.canvas"
name = "Canvas"
entry = "main.lua"
permissions = ["vault.read", "editor.write"]

[[templates]]
id = "whiteboard"
name = "Whiteboard"
default_folder = "Boards"
starter = "whiteboard.md"

[[templates]]
id = "mindmap"
name = "Mind map"
default_folder = "Boards"
starter = "mindmap.md"

[[views]]
id = "whiteboard"
name = "Whiteboard"
placement = "page"
template = "whiteboard"
handler = "render_whiteboard"

[[views]]
id = "mindmap"
name = "Mind map"
placement = "page"
template = "mindmap"
handler = "render_mindmap"
"#,
    )
    .unwrap();
    fs::write(
        dir.join("whiteboard.md"),
        "```stwdiu-canvas\n{\"shapes\":[],\"links\":[]}\n```\n",
    )
    .unwrap();
    fs::write(dir.join("mindmap.md"), "").unwrap();
    fs::write(
        dir.join("main.lua"),
        r##"
local function split_lines_raw(text)
    local out = {}
    local normalized = text:gsub("\r\n", "\n")
    local pos = 1
    while true do
        local nl = normalized:find("\n", pos, true)
        if not nl then
            local tail = normalized:sub(pos)
            if tail ~= "" then table.insert(out, tail) end
            break
        end
        table.insert(out, normalized:sub(pos, nl - 1))
        pos = nl + 1
    end
    return out
end

local function join_lines(lines)
    if #lines == 0 then return "" end
    return table.concat(lines, "\n") .. "\n"
end

local function parse_mindmap(text)
    local lines = split_lines_raw(text)
    local title_line = nil
    local root_text = stwdiu.document.title ~= "" and stwdiu.document.title or "Mind map"
    for i, line in ipairs(lines) do
        local h = line:match("^# (.+)$")
        if h then
            title_line = i
            root_text = h
            break
        end
    end
    local root = { key = "root", text = root_text, children = {} }
    local stack = { { indent = -1, node = root } }
    local map = { root = { line = title_line, indent = -1, node = root } }
    local count = 0
    for i, line in ipairs(lines) do
        local spaces, body = line:match("^(%s*)%- (.+)$")
        if spaces and body then
            count = count + 1
            local indent = #spaces
            local key = "topic-" .. tostring(count)
            local node = { key = key, text = body, children = {} }
            while #stack > 1 and stack[#stack].indent >= indent do
                table.remove(stack)
            end
            table.insert(stack[#stack].node.children, node)
            table.insert(stack, { indent = indent, node = node })
            map[key] = { line = i, indent = indent, node = node }
        end
    end
    return lines, root, map
end

function render_whiteboard()
    local raw = stwdiu.document.text:match("```stwdiu%-canvas\r?\n(.-)\r?\n```") or '{"shapes":[],"links":[]}'
    return stwdiu.ui.whiteboard(stwdiu.json.decode(raw), { id = stwdiu.document.path, on_change = "draw" })
end

function render_mindmap()
    local _, root = parse_mindmap(stwdiu.document.text)
    local path = stwdiu.document.path
    return stwdiu.ui.mindmap(root, {
        id = path,
        selected = stwdiu.state.get("sel:" .. path),
        viewport = stwdiu.state.get("vp:" .. path),
        on_select = "select",
        on_add = "add",
        on_remove = "remove",
        on_rename = "rename",
        on_viewport = "viewport",
    })
end

function on_action(action, payload)
    local path = stwdiu.document.path
    if action == "draw" and payload then
        local before, _, after = stwdiu.document.text:match("^(.-```stwdiu%-canvas\r?\n)(.-)(\r?\n```.*)$")
        if before and after then
            stwdiu.editor.set_text(before .. payload .. after)
        end
    elseif action == "select" then
        stwdiu.state.set("sel:" .. path, (payload and payload ~= "") and payload or nil)
    elseif action == "viewport" and payload then
        stwdiu.state.set("vp:" .. path, stwdiu.json.decode(payload))
    elseif action == "add" then
        local lines, _, map = parse_mindmap(stwdiu.document.text)
        local parent_key = (payload and payload ~= "") and payload or "root"
        local info = map[parent_key] or map.root
        if not info.line then
            table.insert(lines, "# " .. info.node.text)
            info.line = #lines
        end
        local child_indent = parent_key == "root" and 0 or (info.indent + 2)
        local insert_at = #lines + 1
        if parent_key ~= "root" then
            insert_at = info.line + 1
            while insert_at <= #lines do
                local sp = lines[insert_at]:match("^(%s*)%- ")
                if sp and #sp > info.indent then
                    insert_at = insert_at + 1
                else
                    break
                end
            end
        end
        table.insert(lines, insert_at, string.rep(" ", child_indent) .. "- New idea")
        local new_text = join_lines(lines)
        local _, _, updated_map = parse_mindmap(new_text)
        local next_key = nil
        for k, v in pairs(updated_map) do
            if v.line == insert_at then next_key = k; break end
        end
        stwdiu.state.set("vp:" .. path, nil)
        stwdiu.state.set("sel:" .. path, next_key)
        stwdiu.editor.set_text(new_text)
    elseif action == "rename" and payload then
        local ev = stwdiu.json.decode(payload)
        if not ev or not ev.key or not ev.text then return end
        local lines, _, map = parse_mindmap(stwdiu.document.text)
        local info = map[ev.key]
        if not info then return end
        if ev.key == "root" then
            if info.line then
                lines[info.line] = "# " .. tostring(ev.text)
            else
                table.insert(lines, 1, "# " .. tostring(ev.text))
            end
        elseif info.line then
            lines[info.line] = string.rep(" ", info.indent) .. "- " .. tostring(ev.text)
        end
        stwdiu.editor.set_text(join_lines(lines))
    elseif action == "remove" and payload and payload ~= "root" then
        local lines, _, map = parse_mindmap(stwdiu.document.text)
        local info = map[payload]
        if not info or not info.line then return end
        local last = info.line
        while last + 1 <= #lines do
            local sp = lines[last + 1]:match("^(%s*)%- ")
            if sp and #sp > info.indent then
                last = last + 1
            else
                break
            end
        end
        for i = last, info.line, -1 do
            table.remove(lines, i)
        end
        stwdiu.editor.set_text(join_lines(lines))
    end
end
"##,
    )
    .unwrap();
}

pub(crate) fn install_writing_sprints_fixture(config_dir: &Path) {
    let dir = config_dir.join("plugins/writing-sprints");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        r#"
version = 2
id = "official.writing-sprints"
name = "Writing Sprints"
entry = "main.lua"
permissions = ["vault.read"]

[[views]]
id = "timer"
name = "Writing Sprint"
placement = "panel"
handler = "render_timer"
"#,
    )
    .unwrap();
    fs::write(
        dir.join("main.lua"),
        r#"
local function current_words()
    local total = stwdiu.vault.stats().plain_words or 0
    local doc = stwdiu.document
    if doc and doc.kind == "text" and not doc.template_id then
        local saved = stwdiu.vault.read(doc.path)
        if saved then total = total + doc.words - saved.words end
    end
    return total
end

function render_timer()
    local active = stwdiu.state.get("active")
    if active then
        local rem = math.max(0, (active.ends_at or stwdiu.time.timestamp()) - stwdiu.time.timestamp())
        return stwdiu.ui.countdown({ seconds = rem, duration = active.duration or 1500, label = "Sprint", running = true })
    end
    return stwdiu.ui.countdown({ seconds = 1500, duration = 1500, label = "Ready", running = false })
end

function on_action(action)
    if action == "start_sprint" then
        local words = current_words()
        stwdiu.state.set("active", {
            start_words = words,
            ends_at = stwdiu.time.timestamp() + 1500,
            duration = 1500,
        })
    elseif action == "finish_sprint" then
        local active = stwdiu.state.get("active")
        if not active then return end
        local now_words = current_words()
        local delta = math.max(0, now_words - (active.start_words or 0))
        local sprints = stwdiu.state.get("sprints", {}) or {}
        table.insert(sprints, 1, { words = delta })
        stwdiu.state.set("sprints", sprints)
        stwdiu.state.set("active", nil)
    end
end
"#,
    )
    .unwrap();
}
