-- Writes to sv.db as Player:SetPData does them: 100 in one tick now and then, then 400 in every tick.
-- The time until the next tick is measured too: what the server does after the script counts.
-- Put it in garrysmod/lua/autorun/server, start with +sv_hibernate_think 1, read garrysmod/data/bench_sql.txt.
local OUT = "bench_sql.txt"
local PLAYERS = 5000
file.Write( OUT, "" )

local function save( first, count, value )
	for i = first, first + count - 1 do
		sql.Query( "REPLACE INTO playerpdata ( infoid, value ) VALUES ( " .. sql.SQLStr( "7656119800" .. i .. "[money]" ) .. ", " .. sql.SQLStr( value .. string.rep( "m", 60 ) ) .. " )" )
	end
end

local function median( t )
	table.sort( t )
	return t[ math.ceil( #t / 2 ) ]
end

hook.Add( "Initialize", "bench_sql", function()
	sql.Query( "CREATE TABLE IF NOT EXISTS playerpdata ( infoid TEXT NOT NULL PRIMARY KEY, value TEXT )" )
	sql.Begin()
	save( 1, PLAYERS, "base" )
	sql.Commit()
end )

local n, last, wrote = 0, SysTime(), false
local script, whole, heavy = {}, {}, {}
hook.Add( "Tick", "bench_sql", function()
	local now = SysTime()
	local took = now - last
	last = now
	n = n + 1
	if n < 200 then return end
	if n < 600 then
		if wrote then whole[ #whole + 1 ] = took * 1000 end
		wrote = n % 20 == 0
		if wrote then
			save( 1 + n * 7 % 4000, 100, "n" .. n )
			script[ #script + 1 ] = ( SysTime() - now ) * 1000
		end
		return
	end
	if n > 601 then heavy[ #heavy + 1 ] = took * 1e6 / 400 end
	if n < 615 then
		save( 1 + n * 13 % 4000, 400, "h" .. n )
	elseif n == 615 then
		file.Append( OUT, string.format( "100 writes: %.1f ms in the script, next tick after %.1f ms, %.1f at most\n", median( script ), median( whole ), whole[ #whole ] ) )
		file.Append( OUT, string.format( "400 writes in every tick: %.0f us each, all included\ndone\n", median( heavy ) ) )
	end
end )
