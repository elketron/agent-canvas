-- Plan builder — the native Lua replacement for plan-builder.html.
-- State lives in canvas.state; every change is saved by the host.

local PLANS = {
  starter = { name = "Starter", price = 0, note = "Free forever" },
  team = { name = "Team", price = 12, note = "$12 / seat" },
  scale = { name = "Scale", price = 28, note = "$28 / seat" },
}

local ADDONS = {
  sso = { label = "SSO & SCIM", per = "seat", price = 6, note = "$6 / seat" },
  audit = { label = "Audit log", per = "seat", price = 3, note = "$3 / seat" },
  support = { label = "Priority support", per = "flat", price = 400, note = "$400 / mo" },
}

local ADDON_ORDER = { "sso", "audit", "support" }

local function money(n)
  return string.format("$%d", math.floor(n + 0.5))
end

local function read_state()
  local s = canvas.state.get()
  if type(s) ~= "table" then s = {} end
  local addons = s.addons
  if type(addons) ~= "table" then
    addons = { sso = false, audit = true, support = false }
  end
  return {
    plan = s.plan or "team",
    seats = tonumber(s.seats) or 12,
    addons = {
      sso = addons.sso == true,
      audit = addons.audit ~= false,
      support = addons.support == true,
    },
    annual = s.annual ~= false,
    lastSubmitted = s.lastSubmitted or false,
  }
end

local function enabled_addons(addons)
  local out = {}
  for _, key in ipairs(ADDON_ORDER) do
    if addons[key] then table.insert(out, key) end
  end
  return out
end

function render(ui, canvas)
  local s = read_state()
  local plan = PLANS[s.plan] or PLANS.team

  local seat_total = plan.price * s.seats
  local addon_total = 0
  for _, key in ipairs(ADDON_ORDER) do
    local a = ADDONS[key]
    if s.addons[key] then
      addon_total = addon_total + (a.per == "seat" and a.price * s.seats or a.price)
    end
  end
  local gross = seat_total + addon_total
  local discount = s.annual and gross * 0.2 or 0
  local monthly = gross - discount
  local per_seat = plan.price
  if s.addons.sso then per_seat = per_seat + ADDONS.sso.price end
  if s.addons.audit then per_seat = per_seat + ADDONS.audit.price end
  local effective = per_seat * (s.annual and 0.8 or 1)

  ui.column(function()
    ui.heading("New workspace")
    ui.muted("Pick a plan — everything below is live and saved to the canvas.")
    ui.space(12)

    ui.section("PLAN")
    ui.row(function()
      for _, key in ipairs({ "starter", "team", "scale" }) do
        local p = PLANS[key]
        local label = p.name .. " · " .. p.note
        ui.button(label, { tone = s.plan == key and "accent" or "neutral" }, function()
          canvas.state.update({ plan = key })
        end)
      end
    end)

    ui.space(10)
    ui.section("SEATS")
    ui.row(function()
      ui.slider("seats", 1, 50, {
        value = s.seats,
        on_change = function(v)
          canvas.state.update({ seats = v })
        end,
      })
      ui.text(s.seats .. (s.seats == 1 and " seat" or " seats"))
    end)

    ui.space(10)
    ui.section("ADD-ONS")
    for _, key in ipairs(ADDON_ORDER) do
      local a = ADDONS[key]
      ui.checkbox(a.label .. " — " .. a.note, s.addons[key], function(v)
        local addons = s.addons
        addons[key] = v
        canvas.state.update({ addons = addons })
      end)
    end
    ui.checkbox("Bill annually (−20%)", s.annual, function(v)
      canvas.state.update({ annual = v })
    end)

    ui.space(12)
    ui.divider()
    ui.kv(plan.name .. " seats (" .. s.seats .. " × " .. money(plan.price) .. ")", money(seat_total))
    ui.kv("Add-ons", money(addon_total))
    if s.annual then
      ui.kv("Annual discount (−20%)", "−" .. money(discount))
    end
    ui.row(function()
      ui.text("Total")
      ui.heading(money(monthly) .. " / month")
    end)

    ui.space(12)
    ui.row(function()
      ui.button("Send to agent →", { tone = "accent" }, function()
        canvas.state.update({ lastSubmitted = true })
        canvas.emit("plan:submit", {
          plan = s.plan,
          planName = plan.name,
          seats = s.seats,
          addons = enabled_addons(s.addons),
          billing = s.annual and "annual" or "monthly",
          monthlyTotal = math.floor(monthly + 0.5),
          effectivePerSeat = math.floor(effective * 100 + 0.5) / 100,
        })
        canvas.notify("Plan sent to the agent")
      end)
      ui.muted(s.lastSubmitted and "Last sent ✓" or "Not sent yet")
    end)
  end)
end
