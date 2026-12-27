-- Microseconds of one hook.Run with 1, 4, 16 and 40 hooks, 20 seconds after the start. Results in data/bench_hooks.txt.
timer.Simple(20, function()
	local out, ST = {}, SysTime
	for _, n in ipairs({ 1, 4, 16, 40 }) do
		local ev, hits = "bench_ev" .. n, 0
		for i = 1, n do hook.Add(ev, "bench_h" .. i, function(a) hits = hits + a end) end
		local best = 1e9
		for _ = 1, 5 do local t = ST() for i = 1, 20000 do hook.Run(ev, 1) end best = math.min(best, (ST() - t) / 20000 * 1e6) end
		out[#out + 1] = string.format("%d hooks=%.4f", n, best)
		if hits ~= n * 100000 then out[#out + 1] = "WRONG COUNT " .. n .. "=" .. hits end
	end
	file.Write("bench_hooks.txt", table.concat(out, "\n"))
end)
