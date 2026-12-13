-- State inspector — the native Lua replacement for state-inspector.html.
-- "mounts" counts how often the Lua board starts (a content edit reloads it).

local booted = false

local function normalize(s)
  if type(s) ~= "table" then s = {} end
  return {
    count = tonumber(s.count) or 0,
    mounts = tonumber(s.mounts) or 0,
    saves = tonumber(s.saves) or 0,
    updatedAt = s.updatedAt,
  }
end

function render(ui, canvas)
  if not booted then
    booted = true
    local s = normalize(canvas.state.get())
    s.mounts = s.mounts + 1
    canvas.state.set(s)
  end

  local s = normalize(canvas.state.get())

  local function commit(patch)
    local next = normalize(canvas.state.get())
    for k, v in pairs(patch) do
      next[k] = v
    end
    next.saves = next.saves + 1
    next.updatedAt = "just now"
    canvas.state.set(next)
  end

  ui.column(function()
    ui.heading("State survives reloads")
    ui.muted("Each reload bumps “mounts”. Content edits reload the app; the counter keeps counting.")
    ui.space(12)

    ui.row(function()
      ui.button("−", {}, function() commit({ count = s.count - 1 }) end)
      ui.heading(tostring(s.count))
      ui.button("+", {}, function() commit({ count = s.count + 1 }) end)
    end)

    ui.space(8)
    ui.row(function()
      ui.button("Reset", {}, function() commit({ count = 0 }) end)
      ui.button("Send state to agent →", { tone = "accent" }, function()
        canvas.emit("counter:state", { count = s.count, mounts = s.mounts })
        canvas.notify("Counter state sent to the agent")
      end)
    end)

    ui.space(12)
    ui.grid(3, function()
      ui.metric("MOUNTS", s.mounts)
      ui.metric("SAVED", s.saves > 0 and (s.saves .. "×") or "—")
      ui.metric("MODE", "canvas")
    end)

    ui.space(10)
    ui.code("json", canvas.json.encode({
      count = s.count,
      mounts = s.mounts,
      saves = s.saves,
      updatedAt = s.updatedAt,
    }, true))
    ui.muted("The agent can read this state, and Send records it as an event.")
  end)
end
