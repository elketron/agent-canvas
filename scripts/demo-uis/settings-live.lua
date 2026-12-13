-- Settings — live interactive (Aether tabs/spaces/incognito look stage).
-- Edits produce a live config.toml preview and emit settings_saved.

local pending_provider = ""

local function defaults()
  return {
    endpoint = "https://ai.ts.elketron.com/v1",
    model = "qwen3.8-flash-next-ud-q4_k_xl",
    trustedProviders = { "ai.ts.elketron.com" },
    networkTools = false,
    shell = "/bin/fish",
    editor = "nvim",
    system1 = "d1-2B",
  }
end

local function read_state()
  local s = canvas.state.get()
  if type(s) ~= "table" then s = {} end
  local d = defaults()
  return {
    endpoint = s.endpoint or d.endpoint,
    model = s.model or d.model,
    trustedProviders = type(s.trustedProviders) == "table" and s.trustedProviders or d.trustedProviders,
    networkTools = s.networkTools == true,
    shell = s.shell or d.shell,
    editor = s.editor or d.editor,
    system1 = s.system1 or d.system1,
  }
end

local function host_of(url)
  local rest = tostring(url or ""):gsub("^%a+://", "")
  return rest:match("^[^/]+") or rest
end

local function is_trusted(list, target)
  local wanted = string.lower(target)
  for _, entry in ipairs(list) do
    if string.lower(tostring(entry)) == wanted then return true end
  end
  return false
end

local function toml(s)
  local q = function(v) return canvas.json.encode(v) end
  local providers = {}
  for _, entry in ipairs(s.trustedProviders) do
    table.insert(providers, q(entry))
  end
  return table.concat({
    "[provider]",
    "base_url = " .. q(s.endpoint),
    "model = " .. q(s.model),
    "",
    "[system1]",
    "model = " .. q(s.system1),
    "",
    "[terminal]",
    "shell = " .. q(s.shell),
    "editor = " .. q(s.editor),
    "",
    "[incognito]",
    "trusted_providers = [" .. table.concat(providers, ", ") .. "]",
    "network_tools = " .. tostring(s.networkTools),
  }, "\n")
end

function render(ui, canvas)
  local s = read_state()
  local host = host_of(s.endpoint)
  local provider_ok = is_trusted(s.trustedProviders, host)
  local claude_ok = is_trusted(s.trustedProviders, "claude")
  local opencode_ok = is_trusted(s.trustedProviders, "opencode")
  local status = #s.trustedProviders == 0
    and "local only"
    or ("incognito · trusted: " .. table.concat(s.trustedProviders, ", "))

  ui.scroll(function()
    ui.column(function()
      ui.row(function()
        ui.heading("Settings")
        ui.badge("live demo", "ok")
        ui.badge(status, #s.trustedProviders == 0 and "neutral" or "accent")
      end)

      ui.space(10)
      ui.section("PROVIDERS & MODELS")
      ui.card({ spine = "accent" }, function()
        ui.muted("Base URL · includes /v1")
        ui.input("endpoint", { placeholder = "https://ai.example.com/v1" })
        ui.muted("Model")
        ui.input("model", { placeholder = "model id" })
        ui.space(6)
        ui.muted("Trusted providers (incognito)")
        for idx, entry in ipairs(s.trustedProviders) do
          ui.row(function()
            ui.text(tostring(entry))
            ui.button("Remove", { tone = "err" }, function()
              local next = read_state()
              table.remove(next.trustedProviders, idx)
              canvas.state.set(next)
              canvas.notify("Removed " .. tostring(entry))
            end)
          end)
        end
        ui.row(function()
          ui.input("__pending_provider", {
            value = pending_provider,
            placeholder = "ai.example.com, host:port, or claude",
            on_change = function(v) pending_provider = v end,
          })
          ui.button("Add", { tone = "accent" }, function()
            local v = pending_provider:match("^%s*(.-)%s*$")
            if v == "" then return end
            local next = read_state()
            for _, entry in ipairs(next.trustedProviders) do
              if string.lower(tostring(entry)) == string.lower(v) then
                pending_provider = ""
                return
              end
            end
            table.insert(next.trustedProviders, v)
            canvas.state.set(next)
            pending_provider = ""
            canvas.notify("Trusted " .. v)
          end)
        end)
        ui.checkbox(
          "Network tools — web/search/MCP inside incognito",
          s.networkTools,
          function(v) canvas.state.update({ networkTools = v }) end
        )
        ui.muted(string.format(
          "Configured now: provider %s (%s), system1 %s (%s), claude CLI (%s), opencode CLI (%s).",
          host,
          provider_ok and "trusted" or "not trusted",
          host,
          provider_ok and "trusted" or "not trusted",
          claude_ok and "trusted" or "not trusted",
          opencode_ok and "trusted" or "not trusted"
        ))
      end)

      ui.space(10)
      ui.section("TERMINAL & SYSTEM")
      ui.card({ spine = "info" }, function()
        ui.muted("Login shell")
        ui.input("shell", { placeholder = "/bin/fish" })
        ui.muted("Editor")
        ui.input("editor", { placeholder = "nvim" })
        ui.muted("System-1 model")
        ui.input("system1", { placeholder = "d1-2B" })
      end)

      ui.space(10)
      ui.section("GENERATED config.toml")
      ui.code("toml", toml(s))
      ui.muted("Edit trusted_providers and the fields above to see the generated config update.")

      ui.space(12)
      ui.row(function()
        ui.muted("Matches the shipped Settings modal schema.")
        ui.button("Reset", {}, function()
          canvas.state.set(defaults())
          canvas.notify("Settings reset")
        end)
        ui.button("Save config.toml", { tone = "accent" }, function()
          local next = read_state()
          canvas.state.set(next)
          canvas.emit("settings_saved", next)
          canvas.notify("Saved · settings_saved emitted")
        end)
      end)
    end)
  end)
end
