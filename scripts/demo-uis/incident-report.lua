-- Incident INC-2026-114 — the native Lua replacement for incident-report.html.
-- A compact live incident workspace: metrics, resources, timeline, triage, notes, actions.

local INC = "INC-2026-114"
local TITLE = "Checkout latency spike — EU West"

local STATUS = {
  new = { label = "Investigating", tone = "err" },
  acknowledged = { label = "Acknowledged", tone = "warn" },
  mitigated = { label = "Mitigated", tone = "accent" },
  resolved = { label = "Resolved", tone = "ok" },
}

local NEXT_STATUS = {
  new = "acknowledged",
  acknowledged = "mitigated",
  mitigated = "resolved",
  resolved = "acknowledged",
}

local NEXT_LABEL = {
  new = "Acknowledge incident",
  acknowledged = "Mark mitigated",
  mitigated = "Resolve incident",
  resolved = "Reopen incident",
}

local CHECK_ITEMS = {
  { id = "blast", text = "Confirmed blast radius (checkout-api + 3 function apps)" },
  { id = "deploy", text = "Checked last deployment (checkout-api@2.14.3)" },
  { id = "notify", text = "Notified #payments-oncall" },
  { id = "status", text = "Drafted customer status update" },
}

local METRICS = {
  {
    key = "errors", label = "Failed requests", base = 0.3, incident = 12.4,
    mitigated = 2.1, resolved = 0.3, baseText = "0.3%",
    fmt = function(v) return string.format("%.1f%%", v) end,
    delta = function(v) return string.format("%.1f pts", v - 0.3) end,
  },
  {
    key = "latency", label = "p95 latency", base = 420, incident = 3800,
    mitigated = 780, resolved = 420, baseText = "420ms",
    fmt = function(v)
      if v >= 1000 then return string.format("%.1fs", v / 1000) end
      return string.format("%dms", math.floor(v + 0.5))
    end,
    delta = function(v)
      if v - 420 >= 1000 then return string.format("%.1fs", (v - 420) / 1000) end
      return string.format("%dms", math.floor(v - 420 + 0.5))
    end,
  },
  {
    key = "exceptions", label = "Exceptions / min", base = 12, incident = 214,
    mitigated = 40, resolved = 12, baseText = "12/min",
    fmt = function(v) return string.format("%d", math.floor(v + 0.5)) end,
    delta = function(v) return string.format("%d", math.floor(v - 12 + 0.5)) end,
  },
  {
    key = "failures", label = "Function failures", base = 0, incident = 38,
    mitigated = 6, resolved = 0, baseText = "0",
    fmt = function(v) return string.format("%d", math.floor(v + 0.5)) end,
    delta = function(v) return string.format("%d", math.floor(v + 0.5)) end,
  },
}

local BASE_TIMELINE = {
  { off = -42, text = "Incident detected by Application Insights smart detection", src = "Application Insights" },
  { off = -40, text = "Alert fired: checkout-api p95 latency > 2s for 5m", src = "Azure Monitor" },
  { off = -38, text = "Correlated to deployment checkout-api@2.14.3", src = "Deployment" },
  { off = -21, text = "checkout-processor failure rate 38% — retries exhausted", src = "Function App" },
  { off = -12, text = "Auto-escalated to payments-oncall (P1 rotation)", src = "Azure Monitor" },
}

local booted = false

local function default_state()
  return {
    v = 1,
    status = "new",
    severity = "SEV-2",
    owner = "payments-oncall",
    startedAt = 0,
    resolvedAt = nil,
    notes = "",
    checklist = { blast = true, deploy = false, notify = false, status = false },
    timeline = {},
    pages = 0,
    handedOffAt = nil,
  }
end

local function read_state()
  local s = canvas.state.get()
  if type(s) ~= "table" or not s.v then
    s = default_state()
    canvas.state.set(s)
  end
  if type(s.checklist) ~= "table" then s.checklist = default_state().checklist end
  if type(s.timeline) ~= "table" then s.timeline = {} end
  return s
end

local function target_for(m, status)
  if status == "resolved" then return m.resolved end
  if status == "mitigated" then return m.mitigated end
  return m.incident
end

local function series_for(m, status)
  local target = target_for(m, status)
  local arr = {}
  for i = 1, 24 do
    local t = (i - 1) / 23
    local base
    if status == "new" then
      base = target
    else
      base = m.incident + (target - m.incident) * math.min(1, t * 1.15)
    end
    local wobble = math.sin(i * 0.77) * math.max(math.abs(target) * 0.035, m.base * 0.02, 0.004)
    arr[i] = math.max(0, base + wobble)
  end
  return arr
end

local function tone_for(m, v, status)
  if status == "resolved" then return "ok" end
  if status == "mitigated" then return "warn" end
  if v > m.base * 1.5 + 0.01 then return "err" end
  if v > m.base * 1.1 + 0.01 then return "warn" end
  return "ok"
end

local function add_timeline(s, text, src)
  if type(s.timeline) ~= "table" then s.timeline = {} end
  table.insert(s.timeline, { at = "now", text = text, src = src })
  while #s.timeline > 40 do table.remove(s.timeline, 1) end
end

local function timeline_markdown(s)
  local lines = { "### Timeline" }
  for i = #s.timeline, 1, -1 do
    local e = s.timeline[i]
    table.insert(lines, string.format("- **now** — %s · _%s_", e.text, e.src))
  end
  for _, e in ipairs(BASE_TIMELINE) do
    table.insert(lines, string.format("- **T%+dm** — %s · _%s_", e.off, e.text, e.src))
  end
  return table.concat(lines, "\n")
end

local function resource_rows(status)
  local resolved = status == "resolved"
  local mitigated = status == "mitigated"
  local degraded = resolved and "Healthy" or (mitigated and "Recovering" or "Degraded")
  local webhook = resolved and "Healthy" or (mitigated and "Draining" or "Backlogged")
  return {
    { "checkout-ai-prod", "Application Insights", degraded },
    { "checkout-processor", "Function App", degraded },
    { "payment-webhook", "Function App", webhook },
    { "order-router", "Function App", "Healthy" },
  }
end

function render(ui, canvas)
  if not booted then
    booted = true
    read_state()
  end

  local s = read_state()
  local status = s.status or "new"
  local st = STATUS[status] or STATUS.new
  local resolved = status == "resolved"
  local mitigated = status == "mitigated"

  ui.scroll(function()
    ui.column(function()
      ui.row(function()
        ui.badge(s.severity or "SEV-2", "err")
        ui.badge(st.label, st.tone)
        if resolved then
          ui.badge("closed", "ok")
        else
          ui.badge("live", "ok")
        end
      end)
      ui.heading(TITLE)
      ui.muted(INC .. " · owner " .. (s.owner or "payments-oncall") .. " · started 14:02 UTC")

      ui.space(12)
      ui.grid(2, function()
        for _, m in ipairs(METRICS) do
          local v = target_for(m, status)
          local tone = tone_for(m, v, status)
          ui.card({ spine = tone }, function()
            local diff = v - m.base
            local at_base = diff <= math.max(m.base * 0.02, 0.001)
            local delta = (resolved or at_base) and "at baseline" or ("↑ " .. m.delta(v))
            ui.metric(m.label, m.fmt(v), { delta = delta, tone = tone })
            ui.sparkline(series_for(m, status), { tone = tone, height = 28 })
            ui.muted("baseline " .. m.baseText)
          end)
        end
      end)

      ui.space(12)
      ui.section("AFFECTED RESOURCES")
      ui.table({ "RESOURCE", "KIND", "STATE" }, resource_rows(status), {})

      ui.space(12)
      ui.markdown(timeline_markdown(s))

      ui.space(12)
      local done = 0
      for _, item in ipairs(CHECK_ITEMS) do
        if s.checklist[item.id] then done = done + 1 end
      end
      ui.section("TRIAGE · " .. done .. "/" .. #CHECK_ITEMS)
      for _, item in ipairs(CHECK_ITEMS) do
        ui.checkbox(item.text, s.checklist[item.id] == true, function(v)
          local next = canvas.state.get()
          if type(next) ~= "table" then next = read_state() end
          if type(next.checklist) ~= "table" then next.checklist = {} end
          next.checklist[item.id] = v
          canvas.state.set(next)
          canvas.emit("incident:triage", { incident = INC, item = item.id, done = v })
        end)
      end

      ui.space(12)
      ui.section("INCIDENT NOTES")
      ui.multiline("notes", {
        rows = 4,
        placeholder = "What do we know? What have we ruled out?",
      })
      ui.row(function()
        ui.button("Save note", {}, function() canvas.notify("Incident note saved") end)
        ui.muted("autosaves to state")
      end)

      ui.space(14)
      ui.divider()
      ui.row(function()
        ui.button(NEXT_LABEL[status] or "Acknowledge incident", { tone = "accent" }, function()
          local next = canvas.state.get()
          if type(next) ~= "table" then next = read_state() end
          local current = next.status or "new"
          local next_status = NEXT_STATUS[current] or "acknowledged"
          next.status = next_status
          next.resolvedAt = next_status == "resolved" and "now" or nil
          local text = next_status == "resolved"
            and "Incident resolved — error rate back to baseline"
            or next_status == "mitigated"
              and "Mitigation applied — rolling back checkout-api@2.14.3"
              or next_status == "acknowledged"
                and "Acknowledged — investigating connection pool saturation"
                or "Incident reopened — investigating"
          add_timeline(next, text, "you")
          canvas.state.set(next)
          canvas.emit("incident:status", { incident = INC, status = next_status })
          canvas.notify(text)
        end)
        ui.button("Page on-call", {}, function()
          local next = canvas.state.get()
          if type(next) ~= "table" then next = read_state() end
          next.pages = (tonumber(next.pages) or 0) + 1
          add_timeline(next, "On-call paged (rotation P1)", "you")
          canvas.state.set(next)
          canvas.emit("incident:page", { incident = INC, pages = next.pages })
          canvas.notify("On-call paged")
        end)
        ui.button("Hand to agent", { tone = "info" }, function()
          local next = canvas.state.get()
          if type(next) ~= "table" then next = read_state() end
          next.handedOffAt = "now"
          add_timeline(next, "Handed the incident to the agent", "you")
          canvas.state.set(next)
          canvas.emit("incident:handoff", {
            incident = INC,
            status = next.status,
            owner = next.owner,
            notes = next.notes,
          })
          canvas.notify("Incident handed to the agent")
        end)
      end)

      ui.space(8)
      ui.row(function()
        ui.muted("Pages: " .. tostring(s.pages or 0))
        ui.button("Reset demo incident", {}, function()
          canvas.state.set(default_state())
          canvas.emit("incident:reset", { incident = INC })
          canvas.notify("Incident reset")
        end)
      end)
    end)
  end)
end
