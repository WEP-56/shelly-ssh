module Main where
{- block {- nested -} comment -}
-- line comment
main :: IO ()
main = putStrLn ("x" ++ show (foldl' (+) 0 [1, 2]))
