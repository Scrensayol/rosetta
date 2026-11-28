-- spec/bump_spec.lua
do
local bump = require 'bump'

describe('bump', function()

  describe('newWorld', function()
    it('creates a world', function()
      assert.truthy(bump.newWorld())
    end)

    it('defaults the cellSize to 64', function()
      assert.equal(bump.newWorld().cellSize, 64)
    end)

    it('can set the cellSize', function()
      assert.equal(bump.newWorld(32).cellSize, 32)
    end)

    it('throws an error if cellsize is not a positive number', function()
      assert.error(function() bump.newWorld(-10) end)
      assert.error(function() bump.newWorld("") end)
    end)
  end)

end)
end

-- spec/rect_spec.lua
do
local rect = require('bump').rect

describe('bump.rect', function()

  describe('detectCollision', function()
    local detect = rect.detectCollision
    describe('when item is static', function()

      describe('when itemRect does not intersect otherRect', function()
        it('returns nil', function()
          local c = detect(0,0,1,1, 5,5,1,1, 0,0)
          assert.is_nil(c)
        end)
      end)

      describe('when itemRect overlaps otherRect', function()
        it('returns overlaps, normal, move, ti, diff, itemRect, otherRect', function()
          local c = detect(0,0,7,6, 5,5,1,1, 0, 0)

          assert.is_true(c.overlaps)
          assert.equals(c.ti, -2)
          assert.same(c.move, {x = 0, y = 0})
          assert.same(c.itemRect, {x=0,y=0,w=7,h=6})
          assert.same(c.otherRect, {x=5,y=5,w=1,h=1})
          assert.same(c.normal, {x=0, y=-1})

        end)
      end)

    end)

    describe('when item is moving', function()
      describe('when itemRect does not intersect otherRect', function()
        it('returns nil', function()
          local c = detect(0,0,1,1, 5,5,1,1, 0,1)
          assert.is_nil(c)
        end)
      end)
      describe('when itemRect intersects otherRect', function()
        it('detects collisions from the left', function()
          local c = detect(1,1,1,1, 5,0,1,1, 6,0)
          assert.equal(c.ti, 0.6)
          assert.same(c.normal, {x=-1, y=0})
        end)
        it('detects collisions from the right', function()
          local c = detect(6,0,1,1, 1,0,1,1, 1,1)
          assert.is_false(c.overlaps)
          assert.equal(c.ti, 0.8)
          assert.same(c.normal, {x=1, y=0})
        end)
        it('detects collisions from the top', function()
          local c = detect(0,0,1,1, 0,4,1,1, 0,5)
          assert.is_false(c.overlaps)
          assert.equal(c.ti, 0.6)
          assert.same(c.normal, {x=0, y=-1})
        end)
        it('detects collisions from the bottom', function()
          local c = detect(0,4,1,1, 0,0,1,1, 0,-1)
          assert.is_false(c.overlaps)
          assert.equal(c.ti, 0.6)
          assert.same(c.normal, {x=0, y=1})
        end)
      end)
      it('does not get caught by nasty corner cases', function()
        assert.is_nil(detect( 0,16,16,16, 16,0,16,16, -1,15))
      end)
    end)
  end)
end)

end

-- spec/responses_spec.lua
do
local bump            = require('bump')
local detect          = bump.rect.detectCollision
local responses  = bump.responses

local world = bump.newWorld()

local touch = function(x,y,w,h, ox,oy,ow,oh, goalX, goalY)
  local col = detect(x,y,w,h, ox,oy,ow,oh, goalX, goalY)
  return {col.touch.x, col.touch.y, col.normal.x, col.normal.y}
end

local slide = function(x,y,w,h, ox,oy,ow,oh, goalX, goalY)
  local col = detect(x,y,w,h, ox,oy,ow,oh, goalX, goalY)
  responses.slide(world, col, x, y, w, h, goalX, goalY)
  return {col.touch.x, col.touch.y, col.normal.x, col.normal.y, col.slide.x, col.slide.y}
end

local bounce = function(x,y,w,h, ox,oy,ow,oh, goalX, goalY)
  local col = detect(x,y,w,h, ox,oy,ow,oh, goalX, goalY)
  responses.bounce(world, col, x, y, w, h, goalX, goalY)
  return {col.touch.x, col.touch.y, col.normal.x, col.normal.y, col.bounce.x, col.bounce.y }
end

describe('bump.responses', function()
  describe('touch', function()
    describe('when resolving collisions', function()
      describe('on overlaps', function()
        describe('when there is no movement', function()
          it('returns the left,top coordinates of the minimum displacement on static items', function()

            --                                          -2-1 0 1 2 3 4 5 6 7 8 9 10
            --      -2 -1 0 1 2 3 4 5 6 7 8 9           -2 · ┌–––┐ · ┌–––┐ · ┌–––┐ ·
            --      -1  ┌–––┐ · ┌–––┐ · ┌–––┐           -1 · │0-1│ · │0-1│ · │0-1│ ·
            --       0  │ ┌–––––––––––––––┐ │ 1  2  3    0 · └–┌–––––––––––––––┐–┘ ·
            --       1  └–│–┘ · └–––┘ · └–│–┘            1 · · │ · · · · · · · │ · ·
            --       2  · │ · · · · · · · │ ·            2 · · │ · · · · · · · │ · ·
            --       3  ┌–│–┐ · ┌–––┐ · ┌–│–┐            3 ┌–––│ · · · · · · · │–––┐
            --       4  │ │ │ · │ · │ · │ │ │ 4  5  6    4 -1 0│ · · · · · · · │1 0│
            --       5  └–│–┘ · └–––┘ · └–│–┘            5 └–––│ · · · · · · · │–––┘
            --       6  · │ · · · · · · · │ ·            6 · · │ · · · · · · · │ · ·
            --       7  ┌–│–┐ · ┌–––┐ · ┌–│–┐            7 · · │ · · · · · · · │ · ·
            --       8  │ └–––––––––––––––┘ │ 7  8  9    8 · ┌–└–––––––––––––––┘–┐ ·
            --       9  └–––┘ · └–––┘ · └–––┘            9 · │0 1│ · ╎0 1╎ · │0 1│ ·
            --      10                                  10 · └–––┘ · └╌╌╌┘ · └–––┘ ·

            assert.same(touch(-1,-1,2,2, 0,0,8,8), {-1,-2, 0, -1}) -- 1
            assert.same(touch( 3,-1,2,2, 0,0,8,8), { 3,-2, 0, -1}) -- 2
            assert.same(touch( 7,-1,2,2, 0,0,8,8), { 7,-2, 0, -1}) -- 3

            assert.same(touch(-1, 3,2,2, 0,0,8,8), {-2, 3, -1, 0}) -- 4
            assert.same(touch( 3, 3,2,2, 0,0,8,8), { 3, 8,  0, 1}) -- 5
            assert.same(touch( 7, 3,2,2, 0,0,8,8), { 8, 3,  1, 0}) -- 6

            assert.same(touch(-1, 7,2,2, 0,0,8,8), {-1, 8,  0, 1}) -- 7
            assert.same(touch( 3, 7,2,2, 0,0,8,8), { 3, 8,  0, 1}) -- 8
            assert.same(touch( 7, 7,2,2, 0,0,8,8), { 7, 8,  0, 1}) -- 9

          end)
        end)

        describe('when the item is moving', function()
          it('returns the left,top coordinates of the overlaps with the movement line, opposite direction', function()
            assert.same(touch(3,3,2,2, 0,0,8,8, 4, 3), { -2,  3, -1,  0})
            assert.same(touch(3,3,2,2, 0,0,8,8, 2, 3), {  8,  3,  1,  0})
            assert.same(touch(3,3,2,2, 0,0,8,8, 2, 3), {  8,  3,  1,  0})
            assert.same(touch(3,3,2,2, 0,0,8,8, 3, 4), {  3, -2,  0, -1})
            assert.same(touch(3,3,2,2, 0,0,8,8, 3, 2), {  3,  8,  0,  1})
          end)
        end)
      end)

      describe('on tunnels', function()
        it('returns the coordinates of the item when it starts touching the other, and the normal', function()
          assert.same(touch(-3, 3,2,2, 0,0,8,8, 3,3), { -2,  3, -1,  0})
          assert.same(touch( 9, 3,2,2, 0,0,8,8, 3,3), {  8,  3,  1,  0})
          assert.same(touch( 3,-3,2,2, 0,0,8,8, 3,3), {  3, -2,  0, -1})
          assert.same(touch( 3, 9,2,2, 0,0,8,8, 3,3), {  3,  8,  0,  1})
        end)
      end)
    end)
  end)

  describe('slide', function()
    it('slides on overlaps', function()
      assert.same(slide(3,3,2,2, 0,0,8,8, 4, 5), { 0.5, -2, 0,-1, 4, -2})
      assert.same(slide(3,3,2,2, 0,0,8,8, 5, 4), { -2, 0.5, -1,0, -2, 4})
      assert.same(slide(3,3,2,2, 0,0,8,8, 2, 1), { 5.5, 8, 0,1, 2, 8})
      assert.same(slide(3,3,2,2, 0,0,8,8, 1, 2), { 8, 5.5, 1,0, 8, 2})
    end)

    it('slides over tunnels', function()
      assert.same(slide(10,10,2,2, 0,0,8,8, 1, 4), { 7, 8, 0, 1, 1, 8})
      assert.same(slide(10,10,2,2, 0,0,8,8, 4, 1), { 8, 7, 1, 0, 8, 1})

      -- perfect corner case:
      assert.same(slide(10,10,2,2, 0,0,8,8, 1, 1), { 8, 8, 1, 0, 8, 1})
    end)
  end)

  describe('bounce', function()
    it('bounces on overlaps', function()
      assert.same(bounce( 3, 3,2,2, 0,0,8,8, 4, 5), { 0.5, -2, 0,-1, 4, -9})
      assert.same(bounce( 3, 3,2,2, 0,0,8,8, 5, 4), { -2, 0.5, -1,0, -9, 4})
      assert.same(bounce( 3, 3,2,2, 0,0,8,8, 2, 1), { 5.5, 8, 0,1, 2, 15})
      assert.same(bounce( 3, 3,2,2, 0,0,8,8, 1, 2), { 8, 5.5, 1,0, 15,2})
    end)

    it('bounces over tunnels', function()
      assert.same(bounce(10,10,2,2, 0,0,8,8, 1, 4), { 7, 8, 0, 1, 1, 12})
      assert.same(bounce(10,10,2,2, 0,0,8,8, 4, 1), { 8, 7, 1, 0, 12, 1})

      -- perfect corner case:
      assert.same(bounce(10,10,2,2, 0,0,8,8, 1, 1), { 8, 8, 1, 0, 15, 1})
    end)
  end)
end)
end

-- spec/World_spec.lua
do
local bump = require 'bump'

describe('World', function()
  local world

  before_each(function()
    world = bump.newWorld()
  end)

  local collect = function(t, field_name)
    local res = {}
    for i,v in ipairs(t) do res[i] = v[field_name] end
    return res
  end

  local sorted = function(array)
    table.sort(array)
    return array
  end

  describe(':add', function()
    it('requires something + 4 numbers', function()
      assert.error(function() world:add({}) end)
      assert.error(function() world:add({}, 40) end)
      assert.error(function() world:add() end)
    end)

    it('returns the added item', function()
      local item = {}
      assert.equals(item, world:add(item, 1,1,1,1))
    end)

    it('throws an error if the object was already added', function()
      local obj = world:add({}, 0,0,10,10)
      assert.error(function() world:add(obj, 0,0,10,10) end)
    end)

    describe('when the world is empty', function()
      it('creates as many cells as needed to hold the item', function()
        world:add({}, 0,0,10,10) -- adss one cell
        assert.equal(world:countCells(), 1)

        world:add({}, 100,100,10,10) -- adds a separate single cell
        assert.equal(world:countCells(), 2)

        world:add({}, 0,0,100,10) -- occupies 2 cells, but just adds one (the other is already added)
        assert.equal(world:countCells(), 3)

        world:add({}, 0,0,100,10) -- occupies 2 cells, but just adds one (the other is already added)
        assert.equal(world:countCells(), 3)

        world:add({}, 300,300,64,64) -- adds 8 new cells
        assert.equal(world:countCells(), 7)
      end)
    end)
  end)

  describe(':update', function()

    describe('when the object is not there', function()
      it('throws an error', function()
        assert.is_error(function() world:update({}, 0,0) end)
      end)
    end)

    it('updates the object', function()
      local a = world:add({}, 0,0,10,10)
      world:update(a, 40,40, 20,20)
      assert.same({world:getRect(a)}, {40,40,20,20})
    end)

    describe('when no width or height is given', function()
      it('takes width and height from its previous value', function()
        local a = world:add({}, 0,0,10,10)
        world:update(a, 5,5)
        assert.same({5,5,10,10}, {world:getRect(a)})
      end)
    end)

    describe('when the object stays in the same group of cells', function()
      it('does not invoke remove and add', function()
        local a = world:add({}, 0,0,10,10)

        spy.on(world, 'remove')
        spy.on(world, 'add')

        world:update(a, 1,1, 11,11)

        assert.spy(world.remove).was.called(0)
        assert.spy(world.add).was.called(0)
      end)
    end)
  end)

  describe(':project', function()
    it('throws an error if when not given a rect', function()
      assert.error(function() world:project() end)
    end)

    describe('when the world is empty', function()
      it('returns an empty list of collisions', function()
        assert.same(world:project({}, 1,2,3,4), {})
      end)
    end)

    describe('when the world is not empty', function()
      it('returns a list of collisions', function()
        world:add({'a'}, 0,0,10,10)
        world:add({'c'}, 14,16,10,10)
        assert.same(#world:project({}, 4,6,10,10), 1)
      end)

      describe('when next futureX & Y are passed', function()
        it('still handles intersections as before', function()
          world:add({'a'}, 0,0, 2,2)
          assert.same(#world:project({}, 1,1,2,2, 1, 1), 1)
        end)

        it('detects and tags tunneling correctly', function()
          world:add({'a'},  1,0, 2,1)
          assert.same(#world:project({}, -5,0,4,1, 5,0), 1)
        end)

        it('detects the case where an object was touching another without intersecting, and then penetrates', function()
          world:add({'b'}, 0,0,32,100)
          assert.same(#world:project({}, 32,50,20,20, 30,50), 1)
        end)

        it('returns a list of collisions sorted by ti', function()
          world:add({'b'}, 70,0, 10,10)
          world:add({'c'}, 50,0, 10,10)
          world:add({'d'}, 90,0, 10,10)

          local col = world:project({}, 110,0,10,10, 10,0)

          assert.same(collect(col, 'ti'), {0.1, 0.3, 0.5})
        end)
      end) -- when FutureX & Y are passed

      describe('the filter param', function()
        it('deactivates collisions when filter returns false', function()
          world:add({'b'}, 70,0, 10,10)
          world:add({'c'}, 50,0, 10,10)
          local d = world:add({'d'}, 90,0, 10,10)

          local cols = world:project({}, 110,0, 10,10, 10, 0, function(item, obj)
            return obj ~= d and "touch"
          end)

          assert.same(#cols, 2)
        end)
      end)
    end) -- when the world is not empty
  end) -- :project

  describe(':remove', function()
    it('throws an error if the item does not exist', function()
      assert.error(function() world:remove({}) end)
    end)
    it('makes the item disappear from the world', function()
      local a = world:add({'a'}, 0,0, 10,10)
      assert.same(#world:project({}, 5,0,1,1), 1)
      world:remove(a)
      assert.same(#world:project({}, 5,0,1,1), 0)
    end)
    it('marks empty cells & rows for deallocation', function()
      world:add({'a'}, 0,0, 10, 10)
      local b = world:add({'b'}, 200,200, 10,10)
      assert.same(world:countCells(), 2)
      world:remove(b)
      assert.same(world:countCells(), 2)
      collectgarbage('collect')
      assert.same(world:countCells(), 1)
    end)
  end)

  describe(':toCell', function()
    it('returns the coordinates of the cell containing a point', function()
      assert.same({world:toCell(0,0)}, {1,1})
      assert.same({world:toCell(63.9,63.9)}, {1,1})
      assert.same({world:toCell(64,64)}, {2,2})
      assert.same({world:toCell(-1,-1)}, {0,0})
    end)
  end)

  describe(':toWorld', function()
    it('returns the world left,top corner of the given cell', function()
      assert.same({world:toWorld(1,1)}, {0,0})
      assert.same({world:toWorld(2,2)}, {64,64})
      assert.same({world:toWorld(-1,1)}, {-128,0})
    end)
  end)

  describe(':queryRect', function()
    it('throws an error when given an invalid rect', function()
      assert.error(function() world:queryRect(0,0,-1,-1) end)
    end)
    it('returns nothing when the world is empty', function()
      assert.same(world:queryRect(0,0,1,1), {})
    end)
    describe('when the world has items', function()
      local a, b, c, d
      before_each(function()
        a = world:add('a', 10,0, 10,10)
        b = world:add('b', 70,0, 10,10)
        c = world:add('c', 50,0, 10,10)
        d = world:add('d', 90,0, 10,10)
      end)

      it('returns the items inside/partially inside the given rect', function()
        assert.same(sorted(world:queryRect(55, 5, 20, 20)), {b,c})
        assert.same(sorted(world:queryRect(0, 5, 100, 20)), {a,b,c,d})
      end)

      it('only returns the items for which filter returns true', function()
        local filter = function(other) return other == a or other == b or other == d end
        assert.same(sorted(world:queryRect(55, 5, 20, 20, filter)), {b})
        assert.same(sorted(world:queryRect(0, 5, 100, 20, filter)), {a,b,d})
      end)
    end)
  end)

  describe(':queryPoint', function()
    it('returns nothing when the world is empty', function()
      assert.same(world:queryPoint(0,0), {})
    end)
    describe('when the world has items', function()
      local a, b, c
      before_each(function()
        a = world:add('a', 10,0, 10,10)
        b = world:add('b', 15,0, 10,10)
        c = world:add('c', 20,0, 10,10)
      end)

      it('returns the items inside/partially inside the given rect', function()
        assert.same(sorted(world:queryPoint( 4,5)), {})
        assert.same(sorted(world:queryPoint(14,5)), {a})
        assert.same(sorted(world:queryPoint(16,5)), {a,b})
        assert.same(sorted(world:queryPoint(21,5)), {b,c})
        assert.same(sorted(world:queryPoint(26,5)), {c})
        assert.same(sorted(world:queryPoint(31,5)), {})
      end)

      it('the items are ignored when filter is present and returns false for them', function()
        local filter = function(other) return other ~= b end
        assert.same(sorted(world:queryPoint( 4,5, filter)), {})
        assert.same(sorted(world:queryPoint(14,5, filter)), {a})
        assert.same(sorted(world:queryPoint(16,5, filter)), {a})
        assert.same(sorted(world:queryPoint(21,5, filter)), {c})
        assert.same(sorted(world:queryPoint(26,5, filter)), {c})
        assert.same(sorted(world:queryPoint(31,5, filter)), {})
      end)
    end)
  end)

  describe(':querySegment', function()
    it('returns nothing when the world is empty', function()
      assert.same(world:querySegment(0,0,1,1), {})
    end)

    it('does not touch borders', function()
      world:add({'a'}, 10,0, 5,5)
      world:add({'c'}, 20,0, 5,5)

      assert.same(world:querySegment(0,5,  10,0),  {})
      assert.same(world:querySegment(15,5, 20,0),  {})
      assert.same(world:querySegment(26,5, 25,0),  {})
    end)

    describe("when the world has items", function()
      local a, b, c
      before_each(function()
        a = world:add('a',  5,0, 5,10)
        b = world:add('b', 15,0, 5,10)
        c = world:add('c', 25,0, 5,10)
      end)

      it('returns the items touched by the segment, sorted by touch order', function()
        assert.same(world:querySegment(0,5, 11,5),  {a})
        assert.same(world:querySegment(0,5, 17,5),  {a,b})
        assert.same(world:querySegment(0,5, 30,5),  {a,b,c})
        assert.same(world:querySegment(17,5, 26,5), {b,c})
        assert.same(world:querySegment(22,5, 26,5), {c})

        assert.same(world:querySegment(11,5, 0,5),  {a})
        assert.same(world:querySegment(17,5, 0,5),  {b,a})
        assert.same(world:querySegment(30,5, 0,5),  {c,b,a})
        assert.same(world:querySegment(26,5, 17,5), {c,b})
        assert.same(world:querySegment(26,5, 22,5), {c})
      end)

      it('filters out items when filter does not return true for them', function()
        local filter = function(other) return other ~= a and other ~= c end

        assert.same(world:querySegment(0,5, 11,5, filter),  {})
        assert.same(world:querySegment(0,5, 17,5, filter),  {b})
        assert.same(world:querySegment(0,5, 30,5, filter),  {b})
        assert.same(world:querySegment(17,5, 26,5, filter), {b})
        assert.same(world:querySegment(22,5, 26,5, filter), {})

        assert.same(world:querySegment(11,5, 0,5, filter),  {})
        assert.same(world:querySegment(17,5, 0,5, filter),  {b})
        assert.same(world:querySegment(30,5, 0,5, filter),  {b})
        assert.same(world:querySegment(26,5, 17,5, filter), {b})
        assert.same(world:querySegment(26,5, 22,5, filter), {})
      end)
    end)
  end)

  describe(":hasItem", function()
    it('returns wether the world has an item', function()
      local item = {}

      assert.is_false(world:hasItem(item))
      world:add(item, 0,0,1,1)
      assert.is_true(world:hasItem(item))
    end)
    it('does not throw errors with non-tables or nil', function()

      assert.is_false(world:hasItem(false))
      assert.is_false(world:hasItem(1))
      assert.is_false(world:hasItem("hello"))
      assert.is_false(world:hasItem())
    end)
  end)

  describe(":getItems", function()
    it('returns all the items in the world', function()
      local a,b = 'a','b'
      world:add(a, 1,1,1,1)
      world:add(b, 2,2,2,2)
      local items, len = world:getItems()
      table.sort(items)
      assert.same({'a', 'b'}, items)
      assert.equals(2, len)
    end)
  end)

  describe(":countItems", function()
    it('counts the items in the world', function()
      world:add({}, 1,1,1,1)
      world:add({}, 2,2,2,2)
      local count = world:countItems()
      assert.equals(2, count)
    end)
  end)

  describe(":move", function()
    describe('when there are no collisions', function()
      it('it moves the object, and returns zero collisions', function()
        local item = world:add({}, 0,0,1,1)
        assert.same({1,1,{},0}, {world:move(item, 1,1)})
      end)
    end)

    describe('when touching', function()
      it('returns a collision with the first item it touches', function()
        local a  = world:add('a', 0,0,1,1)
        world:add('b', 0,2,1,1)
        world:add('c', 0,3,1,1)
        local x,y,cols,len = world:move(a, 0,5, function() return 'touch' end)
        assert.same({x,y}, {0,1})
        assert.equals(1, len)
        assert.same(collect(cols, 'other'), {'b'})
        assert.same(collect(cols, 'type'),  {'touch'})
        assert.same({0,1,1,1}, {world:getRect(a)})
      end)
    end)

    describe('when crossing', function()
      it('returns a collision with every item it crosses', function()
        local a  = world:add('a', 0,0,1,1)
        world:add('b', 0,2,1,1)
        world:add('c', 0,3,1,1)
        local x,y,cols,len = world:move(a, 0,5, function() return 'cross' end)
        assert.same({x,y}, {0,5})
        assert.equals(2, len)
        assert.same(collect(cols, 'other'), {'b', 'c'})
        assert.same(collect(cols, 'type'),  {'cross', 'cross'})
        assert.same({0,5,1,1}, {world:getRect(a)})
      end)
    end)

    describe('when sliding', function()
      it('slides with every element', function()
        local a  = world:add('a', 0,0,1,1)
        world:add('b', 0,2,1,2)
        world:add('c', 2,1,1,1)
        local x,y,cols,len = world:move(a, 5,5, function() return 'slide' end)
        assert.same({x,y}, {1,5})
        assert.equals(1, len)
        assert.same(collect(cols, 'other'), {'c'})
        assert.same(collect(cols, 'type'),  {'slide'})
        assert.same({1,5,1,1}, {world:getRect(a)})
      end)
    end)

    describe('when bouncing', function()
      it('bounces on each element',function()
        local a  = world:add('a', 0,0,1,1)
        world:add('b', 0,2,1,2)
        local x,y,cols,len = world:move(a, 0,5, function() return 'bounce' end)
        assert.same({x,y}, {0,-3})
        assert.equal(1, len)
        assert.same(collect(cols, 'other'), {'b'})
        assert.same(collect(cols, 'type'),  {'bounce'})
        assert.same({0,-3,1,1}, {world:getRect(a)})
      end)
    end)
  end)
end)
end

