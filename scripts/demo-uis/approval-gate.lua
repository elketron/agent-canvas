-- Approval gate — the native Lua replacement for approval-gate.html.

local function read_state()
  local s = canvas.state.get()
  if type(s) ~= "table" then s = {} end
  return {
    decision = s.decision,
    at = s.at,
  }
end

local function decide(decision)
  canvas.state.set({ decision = decision, at = "just now" })
  canvas.emit("release:decision", {
    decision = decision,
    release = "4.3.0",
    commit = "9f2c41a",
  })
  canvas.notify(decision == "approve" and "Approved 4.3.0" or "Rejected 4.3.0")
end

function render(ui, canvas)
  local s = read_state()
  local decided = s.decision == "approve" or s.decision == "reject"

  ui.column(function()
    ui.section("RELEASE GATE")
    ui.heading("Deploy 4.3.0 to production?")
    ui.muted("Blocking until you decide. Your answer is recorded for the agent.")
    ui.space(10)

    ui.kv("commit", "9f2c41a · main")
    ui.kv("changes", "14 files · 2 migrations")
    ui.kv("checks", "tests ✓ · staging ✓ · rollback plan ✓")
    ui.space(12)

    if decided then
      ui.card({ spine = s.decision == "approve" and "ok" or "err" }, function()
        ui.row(function()
          ui.badge(s.decision == "approve" and "APPROVED" or "REJECTED",
            s.decision == "approve" and "ok" or "err")
          ui.text(s.decision == "approve" and "Deploying 4.3.0" or "Release blocked")
          ui.muted(s.at or "")
        end)
        ui.space(8)
        ui.button("Reset", {}, function()
          canvas.state.set({ decision = nil, at = nil })
          canvas.emit("release:reset", { release = "4.3.0" })
        end)
      end)
      ui.space(8)
      ui.muted("Ask the agent what happens next — it reads this decision with get_ui_events.")
    else
      ui.row(function()
        ui.button("Approve & deploy", { tone = "ok" }, function() decide("approve") end)
        ui.button("Reject", { tone = "err" }, function() decide("reject") end)
      end)
      ui.space(8)
      ui.muted("Waiting for a decision…")
    end
  end)
end
