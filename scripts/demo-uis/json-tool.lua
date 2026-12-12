-- JSON tool — the native Lua replacement for json-tool.html.

local SAMPLE = '{"name":"agent-canvas","interactive":true,"nodes":["plan","gate","counter"],"version":2}'
local booted = false

function render(ui, canvas)
  local s = canvas.state.get()
  if type(s) ~= "table" then s = {} end
  if not booted then
    booted = true
    if type(s.input) ~= "string" then
      s.input = SAMPLE
      canvas.state.set(s)
    end
  end

  local input = type(s.input) == "string" and s.input or SAMPLE
  local value, err = canvas.json.parse(input)
  local valid = err == nil

  local function format(pretty)
    local parsed, parse_err = canvas.json.parse(input)
    if parse_err then
      canvas.notify("Fix the JSON first")
      return
    end
    canvas.state.update({ input = canvas.json.encode(parsed, pretty) })
  end

  ui.column(function()
    ui.row(function()
      ui.heading("JSON")
      ui.badge(valid and "valid" or "invalid", valid and "ok" or "err")
      ui.muted(valid and ("· " .. #input .. " chars") or "")
    end)
    ui.space(8)

    ui.multiline("input", {
      rows = 10,
      placeholder = 'Paste JSON here… e.g. {"hello": "canvas", "n": 3}',
    })

    ui.space(8)
    ui.row(function()
      ui.button("Pretty", {}, function() format(true) end)
      ui.button("Minify", {}, function() format(false) end)
      ui.button("Send to agent →", { tone = "accent" }, function()
        local parsed, parse_err = canvas.json.parse(input)
        if parse_err then
          canvas.notify("Fix the JSON before sending")
          return
        end
        canvas.emit("json:send", { value = parsed })
        canvas.notify("JSON sent to the agent")
      end)
    end)

    if not valid then
      ui.space(8)
      ui.code("text", err)
    end
  end)
end
