-- Mockup control — the native Lua replacement for the stable_cheese control card.
-- Click a screen to ask the agent to build it; send a note for the board.

local STATUS_TONE = {
  todo = "neutral",
  building = "warn",
  review = "info",
  approved = "ok",
}

local function read_state()
  local s = canvas.state.get()
  if type(s) ~= "table" then s = {} end
  return {
    brief = s.brief or "",
    screens = type(s.screens) == "table" and s.screens or {},
    requested = s.requested,
    built = type(s.built) == "table" and s.built or {},
  }
end

function render(ui, canvas)
  local s = read_state()

  ui.column(function()
    ui.section("stable_cheese · UI MOCKUPS")
    ui.heading("Mockup board")
    ui.space(8)
    ui.markdown(s.brief)

    ui.space(12)
    ui.section("SCREENS")
    ui.grid(2, function()
      for _, sc in ipairs(s.screens) do
        local tone = STATUS_TONE[sc.status] or "neutral"
        ui.card({ spine = tone }, function()
          ui.row(function()
            ui.badge(sc.status or "todo", tone)
            ui.text(sc.label or "Untitled")
            ui.muted(sc.sprint or "")
          end)
          ui.muted(sc.what or "")
          ui.button("Ask agent to build →", { tone = "accent" }, function()
            canvas.emit("build-request", { screen = sc.id, label = sc.label })
            canvas.state.update({ requested = sc.id })
            canvas.notify("Requested: " .. tostring(sc.label))
          end)
        end)
      end
    end)

    ui.space(12)
    ui.section("NOTES FOR THE BOARD")
    ui.multiline("note", {
      rows = 2,
      placeholder = "What to change on any screen — or what to build next.",
    })
    ui.row(function()
      ui.button("Send note", { tone = "accent" }, function()
        local note = canvas.state.get().note
        if type(note) ~= "string" or note == "" then
          canvas.notify("Write a note first")
          return
        end
        canvas.emit("board-note", { note = note })
        canvas.state.update({ note = "" })
        canvas.notify("Note sent to the agent")
      end)
      ui.muted("click a screen = ask the agent to build that one")
    end)
  end)
end
